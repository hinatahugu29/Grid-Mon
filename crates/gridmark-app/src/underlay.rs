//! 下絵画像（なぞり描き用の参照画像）の読み込み。文書には保存せず、アプリ実行中のみ保持する。

use std::path::Path;

use eframe::egui;

/// 下絵の長辺をこのピクセル数までに縮小して GPU へ送る。
const MAX_TEXTURE_SIDE: u32 = 2048;

pub struct Underlay {
    pub texture: egui::TextureHandle,
    /// 自動グリッド化（トレース）用に保持する RGBA ピクセル配列。
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// 画像のアスペクト比（幅 / 高さ）。
    pub aspect: f32,
    pub opacity: f32,
    pub visible: bool,
    pub name: String,
}

impl Underlay {
    /// PNG / JPEG を読み込んでテクスチャ化する。
    pub fn load(ctx: &egui::Context, path: &Path) -> Result<Self, String> {
        let img = image::open(path).map_err(|e| format!("画像を読み込めませんでした: {e}"))?;
        let img = if img.width().max(img.height()) > MAX_TEXTURE_SIDE {
            img.resize(
                MAX_TEXTURE_SIDE,
                MAX_TEXTURE_SIDE,
                image::imageops::FilterType::Triangle,
            )
        } else {
            img
        };
        let rgba_img = img.to_rgba8();
        let (w, h) = (rgba_img.width(), rgba_img.height());
        let raw = rgba_img.into_raw();
        let color_image =
            egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &raw);
        let texture = ctx.load_texture("underlay", color_image, egui::TextureOptions::LINEAR);
        Ok(Self {
            texture,
            rgba: raw,
            width: w,
            height: h,
            aspect: w as f32 / h.max(1) as f32,
            opacity: 0.4,
            visible: true,
            name: path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("image")
                .to_string(),
        })
    }
}
