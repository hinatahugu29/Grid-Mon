//! tiny-skia による直接ラスタライズ PNG 書き出しと、favicon 用 ICO / 複数サイズ PNG の生成。

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use tiny_skia::{Color, FillRule, Paint, Path as SkiaPath, PathBuilder, Pixmap, Transform};

use crate::document::{Background, Document, write_atomic};
use crate::export_common::{
    ExportOptions, MAX_CORNER, PathCmd, ViewBox, build_merged_color_shapes, cell_shape,
    contour_path_styled, export_view_box, typical_cell_size,
};
use crate::geometry::parse_hex_color;
use crate::grids::Cell;

/// デフォルトの PNG 書き出しサイズ（1024 x 1024）。
pub const DEFAULT_PNG_SIZE: u32 = 1024;

/// favicon.ico に収めるサイズ。
pub const ICO_SIZES: [u32; 4] = [16, 32, 48, 256];

/// favicon セットとして書き出す PNG のサイズとファイル名。
pub const FAVICON_PNGS: [(u32, &str); 6] = [
    (16, "favicon-16x16.png"),
    (32, "favicon-32x32.png"),
    (180, "apple-touch-icon.png"),
    (192, "android-chrome-192x192.png"),
    (512, "android-chrome-512x512.png"),
    (1024, "icon-1024.png"),
];

/// ドキュメントとセル配列からプリマルチプライド RGBA バッファ（`size * size * 4` バイト）を生成する。
///
/// リアルタイムの仕上がりプレビュー（角丸・隙間・トリム反映）にそのまま利用できる。
pub fn render_rgba_premultiplied_with_options(
    doc: &Document,
    cells: &[Cell],
    size: u32,
    options: &ExportOptions,
) -> Result<(u32, Vec<u8>), String> {
    let pixmap = render_pixmap_with_options(doc, cells, size, options)?;
    Ok((pixmap.width(), pixmap.data().to_vec()))
}

/// 複数サイズ（favicon 一式など）の書き出しで結合・スムージング・パス構築を再利用するための中間表現。
struct PreparedScene {
    vb: ViewBox,
    bg: Option<Color>,
    items: Vec<([u8; 4], SkiaPath, FillRule)>,
}

impl PreparedScene {
    fn build(doc: &Document, cells: &[Cell], options: &ExportOptions) -> Self {
        let vb = export_view_box(doc, cells, options);
        let cell_size = typical_cell_size(cells);
        let radius = if options.corner.is_finite() && options.corner > 0.0 {
            options.corner.clamp(0.0, MAX_CORNER) * cell_size
        } else {
            0.0
        };
        let bg = match doc.background {
            Background::Transparent => None,
            Background::White => Some(Color::WHITE),
            Background::Black => Some(Color::BLACK),
        };

        let fills = doc.visible_fills();
        let mut items = Vec::new();
        if options.merge_same_color {
            let color_shapes = build_merged_color_shapes(fills.as_ref(), cells, options, cell_size);
            for (hex, shapes) in color_shapes {
                let Some(rgba) = parse_hex_color(&hex) else {
                    continue;
                };
                let mut pb = PathBuilder::new();
                for shape in &shapes {
                    for contour in shape {
                        for cmd in contour_path_styled(
                            contour,
                            radius,
                            options.corner_style,
                            options.corner_target,
                            cell_size,
                            &doc.corner_overrides,
                        ) {
                            push_path_cmd(&mut pb, cmd);
                        }
                    }
                }
                if let Some(path) = pb.finish() {
                    items.push((rgba, path, FillRule::EvenOdd));
                }
            }
        } else {
            for cell in cells {
                let Some(hex) = fills.get(&cell.id) else {
                    continue;
                };
                let Some(rgba) = parse_hex_color(hex) else {
                    continue;
                };
                if cell.points.len() < 3 {
                    continue;
                }
                let pts = cell_shape(&cell.points, options.gap);
                let mut pb = PathBuilder::new();
                for cmd in contour_path_styled(
                    &pts,
                    radius,
                    options.corner_style,
                    options.corner_target,
                    cell_size,
                    &doc.corner_overrides,
                ) {
                    push_path_cmd(&mut pb, cmd);
                }
                if let Some(path) = pb.finish() {
                    items.push((rgba, path, FillRule::Winding));
                }
            }
        }

        Self { vb, bg, items }
    }

    fn render_pixmap(&self, size: u32) -> Result<Pixmap, String> {
        let size = size.max(16);
        let mut pixmap =
            Pixmap::new(size, size).ok_or_else(|| "PNG バッファの確保に失敗しました".to_string())?;
        let side = if self.vb.side.is_finite() && self.vb.side > 1e-6 {
            self.vb.side
        } else {
            crate::CANVAS_SIZE
        };
        let scale = (size as f64 / side) as f32;
        let transform = Transform::from_row(
            scale,
            0.0,
            0.0,
            scale,
            -(self.vb.x as f32) * scale,
            -(self.vb.y as f32) * scale,
        );

        pixmap.fill(self.bg.unwrap_or(Color::TRANSPARENT));
        for ([r, g, b, a], path, rule) in &self.items {
            let mut paint = Paint::default();
            paint.set_color_rgba8(*r, *g, *b, *a);
            paint.anti_alias = true;
            pixmap.fill_path(path, &paint, *rule, transform, None);
        }
        Ok(pixmap)
    }

    fn render_png_bytes(&self, size: u32) -> Result<Vec<u8>, String> {
        self.render_pixmap(size)?
            .encode_png()
            .map_err(|e| format!("PNG のエンコードに失敗しました: {e}"))
    }
}

fn render_pixmap_with_options(
    doc: &Document,
    cells: &[Cell],
    size: u32,
    options: &ExportOptions,
) -> Result<Pixmap, String> {
    PreparedScene::build(doc, cells, options).render_pixmap(size)
}

fn push_path_cmd(pb: &mut PathBuilder, cmd: PathCmd) {
    match cmd {
        PathCmd::MoveTo(p) => pb.move_to(p[0] as f32, p[1] as f32),
        PathCmd::LineTo(p) => pb.line_to(p[0] as f32, p[1] as f32),
        PathCmd::QuadTo(c, p) => pb.quad_to(c[0] as f32, c[1] as f32, p[0] as f32, p[1] as f32),
        PathCmd::CubicTo(c1, c2, p) => pb.cubic_to(
            c1[0] as f32,
            c1[1] as f32,
            c2[0] as f32,
            c2[1] as f32,
            p[0] as f32,
            p[1] as f32,
        ),
        PathCmd::Close => pb.close(),
    }
}

/// ドキュメントとセル配列から PNG バイト列を生成する（オプション指定あり）。
pub fn render_png_bytes_with_options(
    doc: &Document,
    cells: &[Cell],
    size: u32,
    options: &ExportOptions,
) -> Result<Vec<u8>, String> {
    let pixmap = render_pixmap_with_options(doc, cells, size, options)?;
    pixmap
        .encode_png()
        .map_err(|e| format!("PNG のエンコードに失敗しました: {e}"))
}

/// ドキュメントとセル配列から PNG バイト列を生成する（キャンバス全体・隙間なし）。
pub fn render_png_bytes_from_cells(
    doc: &Document,
    cells: &[Cell],
    size: u32,
) -> Result<Vec<u8>, String> {
    let options = ExportOptions {
        merge_same_color: false,
        trim: false,
        gap: 0.0,
        ..ExportOptions::default()
    };
    render_png_bytes_with_options(doc, cells, size, &options)
}

/// ドキュメントから PNG バイト列を生成する。
pub fn render_png_bytes(doc: &Document, size: u32) -> Result<Vec<u8>, String> {
    let cells = doc.generate_cells();
    render_png_bytes_from_cells(doc, &cells, size)
}

fn write_bytes(path: &Path, bytes: &[u8], what: &str) -> Result<(), String> {
    write_atomic(path, bytes)
        .map_err(|e| format!("{what} ファイルの書き込みに失敗しました: {e}"))
}

/// PNG を指定パスへ書き出す（オプション指定あり）。
pub fn export_png_to_file_with_options(
    doc: &Document,
    cells: &[Cell],
    size: u32,
    options: &ExportOptions,
    path: &Path,
) -> Result<(), String> {
    let bytes = render_png_bytes_with_options(doc, cells, size, options)?;
    write_bytes(path, &bytes, "PNG")
}

/// PNG を指定パスへ書き出す。
pub fn export_png_to_file(
    doc: &Document,
    cells: &[Cell],
    size: u32,
    path: &Path,
) -> Result<(), String> {
    let bytes = render_png_bytes_from_cells(doc, cells, size)?;
    write_bytes(path, &bytes, "PNG")
}

/// PNG 画像群（サイズ, PNG バイト列）を 1 つの ICO ファイルへ格納する（PNG 埋め込み形式）。
pub fn encode_ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let count = images.len() as u16;
    let header_len = 6 + 16 * images.len();
    let total: usize = header_len + images.iter().map(|(_, b)| b.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total);

    // ICONDIR
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    out.extend_from_slice(&count.to_le_bytes());

    // ICONDIRENTRY
    let mut offset = header_len as u32;
    for (size, bytes) in images {
        let dim = if *size >= 256 { 0u8 } else { *size as u8 };
        out.push(dim); // width
        out.push(dim); // height
        out.push(0); // palette colors
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // color planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += bytes.len() as u32;
    }

    for (_, bytes) in images {
        out.extend_from_slice(bytes);
    }
    out
}

/// 指定フォルダへ favicon セット（favicon.ico ＋ 各種サイズの PNG）を書き出し、書き出したファイル名を返す。
pub fn export_favicon_set(
    doc: &Document,
    cells: &[Cell],
    options: &ExportOptions,
    dir: &Path,
) -> Result<Vec<String>, String> {
    fs::create_dir_all(dir).map_err(|e| format!("フォルダの作成に失敗しました: {e}"))?;
    let scene = PreparedScene::build(doc, cells, options);
    let mut rendered: HashMap<u32, Vec<u8>> = HashMap::new();
    let mut written = Vec::new();

    let mut ico_images = Vec::with_capacity(ICO_SIZES.len());
    for size in ICO_SIZES {
        let bytes = scene.render_png_bytes(size)?;
        rendered.insert(size, bytes.clone());
        ico_images.push((size, bytes));
    }
    write_bytes(&dir.join("favicon.ico"), &encode_ico(&ico_images), "ICO")?;
    written.push("favicon.ico".to_string());

    for (size, name) in FAVICON_PNGS {
        let bytes = if let Some(cached) = rendered.get(&size) {
            cached.clone()
        } else {
            scene.render_png_bytes(size)?
        };
        write_bytes(&dir.join(name), &bytes, "PNG")?;
        written.push(name.to_string());
    }
    Ok(written)
}
