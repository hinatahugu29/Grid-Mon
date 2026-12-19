//! クリーンな SVG 書き出し（自前 XML 生成 + i_overlay による同色セル結合）。

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;

use crate::CANVAS_SIZE;
use crate::document::{Background, Document};
use crate::export_common::{
    ExportOptions, PathCmd, cell_shape, contour_path, export_view_box, typical_cell_size,
};
use crate::geometry::{Point, polygon_signed_area};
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

/// 任意のポリゴン群をユニオン結合する。
fn union_polygons(polys: Vec<Vec<Point>>) -> Vec<Vec<Vec<Point>>> {
    let mut contours: Vec<Vec<Point>> = Vec::with_capacity(polys.len());
    for mut pts in polys {
        if pts.len() < 3 {
            continue;
        }
        // FillRule::NonZero で確実に和集合になるよう、巻き順を統一（正の符号付き面積）
        if polygon_signed_area(&pts) < 0.0 {
            pts.reverse();
        }
        contours.push(pts);
    }
    if contours.is_empty() {
        return Vec::new();
    }
    contours.simplify_shape(FillRule::NonZero)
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

/// ドキュメントとセル配列から SVG 文字列を生成する（オプション指定あり）。
///
/// 色ごとに `id="color-rrggbb"` を付けるため、Figma / Illustrator などで色単位に扱いやすい。
pub fn render_svg_from_cells_with_options(
    doc: &Document,
    cells: &[Cell],
    options: SvgExportOptions,
) -> String {
    let fills = doc.visible_fills();
    let mut grouped: BTreeMap<&str, Vec<&Cell>> = BTreeMap::new();
    for cell in cells {
        if let Some(color) = fills.get(&cell.id) {
            grouped.entry(color.as_str()).or_default().push(cell);
        }
    }

    let vb = export_view_box(doc, cells, &options);
    let radius = if options.corner > 0.0 {
        options.corner.min(crate::export_common::MAX_CORNER) * typical_cell_size(cells)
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
                    append_path_data(&mut d, &contour_path(contour, radius));
                }
            }
            if !d.is_empty() {
                let id = color_id(color);
                let _ = writeln!(
                    svg,
                    r#"  <path id="{id}" fill="{color}" fill-rule="evenodd" d="{d}" />"#
                );
            }
        }
    } else {
        for (color, group_cells) in grouped {
            let id = color_id(color);
            let _ = writeln!(svg, r#"  <g id="{id}" fill="{color}">"#);
            for cell in group_cells {
                if cell.points.len() < 3 {
                    continue;
                }
                let pts = cell_shape(&cell.points, options.gap);
                if radius > 0.0 {
                    let mut d = String::new();
                    append_path_data(&mut d, &contour_path(&pts, radius));
                    let _ = writeln!(svg, r#"    <path d="{d}" />"#);
                    continue;
                }
                svg.push_str(r#"    <polygon points=""#);
                for (i, pt) in pts.iter().enumerate() {
                    if i > 0 {
                        svg.push(' ');
                    }
                    let _ = write!(svg, "{},{}", format_coord(pt[0]), format_coord(pt[1]));
                }
                svg.push_str("\" />\n");
            }
            svg.push_str("  </g>\n");
        }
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
