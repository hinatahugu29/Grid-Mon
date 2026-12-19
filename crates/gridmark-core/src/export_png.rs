//! tiny-skia による直接ラスタライズ PNG 書き出し。

use std::fs;
use std::path::Path;

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

use crate::CANVAS_SIZE;
use crate::document::{Background, Document};
use crate::geometry::parse_hex_color;
use crate::grids::{Cell, generate_cells};

/// デフォルトの PNG 書き出しサイズ（1024 x 1024）。
pub const DEFAULT_PNG_SIZE: u32 = 1024;

/// ドキュメントとセル配列から PNG バイト列を生成する。
pub fn render_png_bytes_from_cells(
    doc: &Document,
    cells: &[Cell],
    size: u32,
) -> Result<Vec<u8>, String> {
    let size = size.max(16);
    let mut pixmap =
        Pixmap::new(size, size).ok_or_else(|| "PNG バッファの確保に失敗しました".to_string())?;

    match doc.background {
        Background::Transparent => pixmap.fill(Color::TRANSPARENT),
        Background::White => pixmap.fill(Color::WHITE),
        Background::Black => pixmap.fill(Color::BLACK),
    }

    let scale = (size as f32) / (CANVAS_SIZE as f32);
    let transform = Transform::from_scale(scale, scale);

    for cell in cells {
        let Some(hex) = doc.fills.get(&cell.id) else {
            continue;
        };
        let Some([r, g, b, a]) = parse_hex_color(hex) else {
            continue;
        };
        if cell.points.len() < 3 {
            continue;
        }

        let mut pb = PathBuilder::new();
        pb.move_to(cell.points[0][0] as f32, cell.points[0][1] as f32);
        for pt in &cell.points[1..] {
            pb.line_to(pt[0] as f32, pt[1] as f32);
        }
        pb.close();

        let Some(path) = pb.finish() else {
            continue;
        };

        let mut paint = Paint::default();
        paint.set_color_rgba8(r, g, b, a);
        paint.anti_alias = true;

        pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None);
    }

    pixmap
        .encode_png()
        .map_err(|e| format!("PNG のエンコードに失敗しました: {e}"))
}

/// ドキュメントから PNG バイト列を生成する。
pub fn render_png_bytes(doc: &Document, size: u32) -> Result<Vec<u8>, String> {
    let cells = generate_cells(&doc.grid);
    render_png_bytes_from_cells(doc, &cells, size)
}

/// PNG を指定パスへ書き出す。
pub fn export_png_to_file(
    doc: &Document,
    cells: &[Cell],
    size: u32,
    path: &Path,
) -> Result<(), String> {
    let bytes = render_png_bytes_from_cells(doc, cells, size)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("ディレクトリの作成に失敗しました: {e}"))?;
    }
    fs::write(path, bytes).map_err(|e| format!("PNG ファイルの書き込みに失敗しました: {e}"))
}
