//! クリーンな SVG 書き出し（自前 XML 生成）。

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::CANVAS_SIZE;
use crate::document::{Background, Document};
use crate::grids::{Cell, generate_cells};

fn format_coord(v: f64) -> String {
    let rounded = (v * 100.0).round() / 100.0;
    let cleaned = if rounded.abs() < 1e-9 { 0.0 } else { rounded };
    let s = format!("{cleaned:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

/// ドキュメントとセル配列から SVG 文字列を生成する。
pub fn render_svg_from_cells(doc: &Document, cells: &[Cell]) -> String {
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

    svg.push_str("</svg>\n");
    svg
}

/// ドキュメントから SVG 文字列を生成する。
pub fn render_svg(doc: &Document) -> String {
    let cells = generate_cells(&doc.grid);
    render_svg_from_cells(doc, &cells)
}

/// SVG を指定パスへ書き出す。
pub fn export_svg_to_file(doc: &Document, cells: &[Cell], path: &Path) -> Result<(), String> {
    let svg = render_svg_from_cells(doc, cells);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("ディレクトリの作成に失敗しました: {e}"))?;
    }
    fs::write(path, svg).map_err(|e| format!("SVG ファイルの書き込みに失敗しました: {e}"))
}
