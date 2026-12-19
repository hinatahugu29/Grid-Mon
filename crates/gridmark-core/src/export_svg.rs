//! クリーンな SVG 書き出し（自前 XML 生成 + i_overlay による同色セル結合）。

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;

use crate::CANVAS_SIZE;
use crate::document::{Background, Document};
use crate::geometry::{Point, polygon_signed_area};
use crate::grids::{Cell, generate_cells};

/// SVG 書き出しオプション。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SvgExportOptions {
    /// true の場合、同色の隣接セルをブーリアンユニオンで 1 形状（`<path>`）へ結合する。
    pub merge_same_color: bool,
}

impl Default for SvgExportOptions {
    fn default() -> Self {
        Self {
            merge_same_color: true,
        }
    }
}

fn format_coord(v: f64) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    let cleaned = if rounded.abs() < 1e-9 { 0.0 } else { rounded };
    let s = format!("{cleaned:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

/// 同色セル群を `i_overlay` でユニオン結合し、輪郭の集合（形状 -> 輪郭 -> 頂点列）を返す。
pub fn union_cell_polygons(cells: &[&Cell]) -> Vec<Vec<Vec<Point>>> {
    let mut contours: Vec<Vec<Point>> = Vec::with_capacity(cells.len());
    for cell in cells {
        if cell.points.len() < 3 {
            continue;
        }
        let mut pts = cell.points.clone();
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

/// ドキュメントとセル配列から SVG 文字列を生成する（オプション指定あり）。
pub fn render_svg_from_cells_with_options(
    doc: &Document,
    cells: &[Cell],
    options: SvgExportOptions,
) -> String {
    let mut grouped: BTreeMap<&str, Vec<&Cell>> = BTreeMap::new();
    for cell in cells {
        if let Some(color) = doc.fills.get(&cell.id) {
            grouped.entry(color.as_str()).or_default().push(cell);
        }
    }

    let size = format_coord(CANVAS_SIZE);
    let mut svg = String::with_capacity(4096);
    let _ = writeln!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}" width="{size}" height="{size}">"#
    );

    match doc.background {
        Background::Transparent => {}
        Background::White => {
            let _ = writeln!(
                svg,
                r##"  <rect width="{size}" height="{size}" fill="#ffffff" />"##
            );
        }
        Background::Black => {
            let _ = writeln!(
                svg,
                r##"  <rect width="{size}" height="{size}" fill="#000000" />"##
            );
        }
    }

    if options.merge_same_color {
        for (color, group_cells) in grouped {
            let shapes = union_cell_polygons(&group_cells);
            if shapes.is_empty() {
                continue;
            }
            let mut d = String::new();
            for shape in &shapes {
                for contour in shape {
                    if contour.len() < 3 {
                        continue;
                    }
                    if !d.is_empty() {
                        d.push(' ');
                    }
                    let _ = write!(
                        d,
                        "M{},{}",
                        format_coord(contour[0][0]),
                        format_coord(contour[0][1])
                    );
                    for pt in &contour[1..] {
                        let _ = write!(d, " L{},{}", format_coord(pt[0]), format_coord(pt[1]));
                    }
                    d.push_str(" Z");
                }
            }
            if !d.is_empty() {
                let _ = writeln!(
                    svg,
                    r#"  <path fill="{color}" fill-rule="evenodd" d="{d}" />"#
                );
            }
        }
    } else {
        for (color, group_cells) in grouped {
            let _ = writeln!(svg, r#"  <g fill="{color}">"#);
            for cell in group_cells {
                if cell.points.len() < 3 {
                    continue;
                }
                svg.push_str(r#"    <polygon points=""#);
                for (i, pt) in cell.points.iter().enumerate() {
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
