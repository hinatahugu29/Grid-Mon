//! クリーンな SVG 書き出し（自前 XML 生成 + i_overlay による同色セル結合・フィレット・面取り・レイヤー別グループ）。

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::CANVAS_SIZE;
use crate::document::{Background, Document, Fills};
use crate::export_common::{
    CornerOverride, ExportOptions, MAX_CORNER, PathCmd, cell_shape, contour_path_styled,
    export_view_box, typical_cell_size, union_polygons,
};
use crate::geometry::Point;
use crate::grids::{Cell, generate_cells};

/// SVG 書き出しオプション（PNG と共通の [`ExportOptions`]）。
pub type SvgExportOptions = ExportOptions;

fn format_coord(v: f64) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    let cleaned = if rounded.abs() < 1e-9 { 0.0 } else { rounded };
    let s = format!("{cleaned:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

/// 同色セル群を `i_overlay` でユニオン結合し、輪郭の集合（形状 -> 輪郭 -> 頂点列）を返す。
pub fn union_cell_polygons(cells: &[&Cell]) -> Vec<Vec<Vec<Point>>> {
    union_polygons(cells.iter().map(|c| c.points.clone()).collect())
}

/// パス命令列を SVG の `d` 属性文字列へ追記する。
fn append_path_data(d: &mut String, cmds: &[PathCmd]) {
    for cmd in cmds {
        if !d.is_empty() {
            d.push(' ');
        }
        let _ = match *cmd {
            PathCmd::MoveTo(p) => write!(d, "M{},{}", format_coord(p[0]), format_coord(p[1])),
            PathCmd::LineTo(p) => write!(d, "L{},{}", format_coord(p[0]), format_coord(p[1])),
            PathCmd::QuadTo(c, p) => write!(
                d,
                "Q{},{} {},{}",
                format_coord(c[0]),
                format_coord(c[1]),
                format_coord(p[0]),
                format_coord(p[1])
            ),
            PathCmd::CubicTo(c1, c2, p) => write!(
                d,
                "C{},{} {},{} {},{}",
                format_coord(c1[0]),
                format_coord(c1[1]),
                format_coord(c2[0]),
                format_coord(c2[1]),
                format_coord(p[0]),
                format_coord(p[1])
            ),
            PathCmd::Close => write!(d, "Z"),
        };
    }
}

/// `#rrggbb` から SVG の要素 ID（`color-rrggbb`）を作る。
fn color_id(color: &str) -> String {
    let hex: String = color
        .trim_start_matches('#')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    format!("color-{}", hex.to_lowercase())
}

fn escape_xml_attr(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[allow(clippy::too_many_arguments)]
fn render_fills_svg_block(
    svg: &mut String,
    fills: &Fills,
    cells: &[Cell],
    options: SvgExportOptions,
    cell_size: f64,
    radius: f64,
    overrides: &[CornerOverride],
    indent: &str,
    id_prefix: Option<&str>,
) {
    let mut grouped: BTreeMap<&str, Vec<&Cell>> = BTreeMap::new();
    for cell in cells {
        if let Some(color) = fills.get(&cell.id) {
            grouped.entry(color.as_str()).or_default().push(cell);
        }
    }
    let has_corner_mod = radius > 0.0 || !overrides.is_empty();

    if options.merge_same_color {
        for (color, group_cells) in grouped {
            let polys = group_cells
                .iter()
                .map(|c| cell_shape(&c.points, options.gap))
                .collect();
            let shapes = union_polygons(polys);
            if shapes.is_empty() {
                continue;
            }
            let mut d = String::new();
            for shape in &shapes {
                for contour in shape {
                    append_path_data(
                        &mut d,
                        &contour_path_styled(
                            contour,
                            radius,
                            options.corner_style,
                            options.corner_target,
                            cell_size,
                            overrides,
                        ),
                    );
                }
            }
            if !d.is_empty() {
                let cid = color_id(color);
                let id = match id_prefix {
                    Some(p) => format!("{p}-{cid}"),
                    None => cid,
                };
                let _ = writeln!(
                    svg,
                    r#"{indent}<path id="{id}" fill="{color}" fill-rule="evenodd" d="{d}" />"#
                );
            }
        }
    } else {
        for (color, group_cells) in grouped {
            let cid = color_id(color);
            let id = match id_prefix {
                Some(p) => format!("{p}-{cid}"),
                None => cid,
            };
            let _ = writeln!(svg, r#"{indent}<g id="{id}" fill="{color}">"#);
            for cell in group_cells {
                if cell.points.len() < 3 {
                    continue;
                }
                let pts = cell_shape(&cell.points, options.gap);
                if has_corner_mod {
                    let mut d = String::new();
                    append_path_data(
                        &mut d,
                        &contour_path_styled(
                            &pts,
                            radius,
                            options.corner_style,
                            options.corner_target,
                            cell_size,
                            overrides,
                        ),
                    );
                    let _ = writeln!(svg, r#"{indent}  <path d="{d}" />"#);
                    continue;
                }
                let _ = write!(svg, r#"{indent}  <polygon points=""#);
                for (i, pt) in pts.iter().enumerate() {
                    if i > 0 {
                        svg.push(' ');
                    }
                    let _ = write!(svg, "{},{}", format_coord(pt[0]), format_coord(pt[1]));
                }
                svg.push_str("\" />\n");
            }
            let _ = writeln!(svg, "{indent}</g>");
        }
    }
}

/// ドキュメントとセル配列から SVG 文字列を生成する（オプション指定あり）。
///
/// 色ごとに `id="color-rrggbb"` を付けるため、Figma / Illustrator などで色単位に扱いやすい。
/// `options.layer_groups` が true かつ複数レイヤーがある場合は、表示中レイヤーごとに `<g id="layer-N">` で分ける。
pub fn render_svg_from_cells_with_options(
    doc: &Document,
    cells: &[Cell],
    options: SvgExportOptions,
) -> String {
    let vb = export_view_box(doc, cells, &options);
    let cell_size = typical_cell_size(cells);
    let radius = if options.corner > 0.0 {
        options.corner.clamp(0.0, MAX_CORNER) * cell_size
    } else {
        0.0
    };
    let (vx, vy, vs) = (format_coord(vb.x), format_coord(vb.y), format_coord(vb.side));
    let size = format_coord(CANVAS_SIZE);
    let mut svg = String::with_capacity(4096);
    let _ = writeln!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vx} {vy} {vs} {vs}" width="{size}" height="{size}">"#
    );

    let bg = match doc.background {
        Background::Transparent => None,
        Background::White => Some("#ffffff"),
        Background::Black => Some("#000000"),
    };
    if let Some(bg) = bg {
        let _ = writeln!(
            svg,
            r#"  <rect id="background" x="{vx}" y="{vy}" width="{vs}" height="{vs}" fill="{bg}" />"#
        );
    }

    if options.layer_groups && !doc.layers.is_empty() {
        for (i, layer) in doc.layers.iter().enumerate() {
            if !layer.visible {
                continue;
            }
            let layer_fills = doc.layer_fills(i);
            let has_in_grid = cells.iter().any(|c| layer_fills.contains_key(&c.id));
            if !has_in_grid {
                continue;
            }
            let layer_id = format!("layer-{i}");
            let label = escape_xml_attr(&layer.name);
            let _ = writeln!(svg, r#"  <g id="{layer_id}" data-name="{label}">"#);
            render_fills_svg_block(
                &mut svg,
                layer_fills,
                cells,
                options,
                cell_size,
                radius,
                &doc.corner_overrides,
                "    ",
                Some(&layer_id),
            );
            svg.push_str("  </g>\n");
        }
    } else {
        let fills = doc.visible_fills();
        render_fills_svg_block(
            &mut svg,
            fills.as_ref(),
            cells,
            options,
            cell_size,
            radius,
            &doc.corner_overrides,
            "  ",
            None,
        );
    }

    svg.push_str("</svg>\n");
    svg
}

/// ドキュメントとセル配列から SVG 文字列を生成する（セル単位のポリゴン出力）。
pub fn render_svg_from_cells(doc: &Document, cells: &[Cell]) -> String {
    render_svg_from_cells_with_options(
        doc,
        cells,
        SvgExportOptions {
            merge_same_color: false,
            ..SvgExportOptions::default()
        },
    )
}

/// ドキュメントから SVG 文字列を生成する（セル単位のポリゴン出力）。
pub fn render_svg(doc: &Document) -> String {
    let cells = generate_cells(&doc.grid);
    render_svg_from_cells(doc, &cells)
}

/// ドキュメントから同色結合済み SVG 文字列を生成する。
pub fn render_svg_merged(doc: &Document) -> String {
    let cells = generate_cells(&doc.grid);
    render_svg_from_cells_with_options(doc, &cells, SvgExportOptions::default())
}

/// SVG を指定パスへ書き出す。
pub fn export_svg_to_file_with_options(
    doc: &Document,
    cells: &[Cell],
    options: SvgExportOptions,
    path: &Path,
) -> Result<(), String> {
    let svg = render_svg_from_cells_with_options(doc, cells, options);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("ディレクトリの作成に失敗しました: {e}"))?;
    }
    fs::write(path, svg).map_err(|e| format!("SVG ファイルの書き込みに失敗しました: {e}"))
}

/// SVG を指定パスへ書き出す（同色結合デフォルト ON）。
pub fn export_svg_to_file(doc: &Document, cells: &[Cell], path: &Path) -> Result<(), String> {
    export_svg_to_file_with_options(doc, cells, SvgExportOptions::default(), path)
}
