//! 仕上がりプレビュー（角丸・隙間・トリム反映）、アイコン枠マスク、ロゴ＋テキストのロックアッププレビュー。

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2};
use gridmark_core::document::{Background, Document};
use gridmark_core::export_common::{CornerOverride, ExportOptions};
use gridmark_core::export_png::render_rgba_premultiplied_with_options;
use gridmark_core::grids::{Cell, GridParams};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

const PREVIEW_TEX_SIZE: u32 = 256;

/// これ以下のセル数なら、仕上がりプレビューをその場で作り直す（十分に速い）。
const SYNC_PREVIEW_MAX_CELLS: usize = 12_000;
/// 高密度では、最後の変更からこの時間だけ待ってから作り直す（塗っている最中は作らない）。
const PREVIEW_DEBOUNCE: Duration = Duration::from_millis(300);

type PreviewKey = (u64, GridParams, Background, ExportOptions, Vec<CornerOverride>, u32);
type PreviewResult = Result<(u32, Vec<u8>), String>;

/// 書き出し設定（角丸・隙間・トリム）を反映した仕上がりプレビューのテクスチャキャッシュ。
///
/// 文書のリビジョンと書き出し設定が変わったときだけ作り直す。セル数が多いときは、
/// 変更が落ち着いてから別スレッドでラスタライズし、描画を止めないようにする。
/// 透明背景でラスタライズした RGBA から「背景合成済み仕上がり」と「単色シルエット用白マスク」を
/// 1 回のラスタライズで同時に生成する。
pub struct ExportPreviewCache {
    tex_size: u32,
    /// true のとき文書背景を合成せず透明背景のまま出力する（メインキャンバス重ね描き用）。
    force_transparent: bool,
    texture: Option<egui::TextureHandle>,
    mask_texture: Option<egui::TextureHandle>,
    built_key: Option<PreviewKey>,
    seen_key: Option<PreviewKey>,
    changed_at: Instant,
    pending: Option<(PreviewKey, Receiver<PreviewResult>)>,
}

impl Default for ExportPreviewCache {
    fn default() -> Self {
        Self::with_size(PREVIEW_TEX_SIZE, false)
    }
}

impl ExportPreviewCache {
    pub fn with_size(tex_size: u32, force_transparent: bool) -> Self {
        Self {
            tex_size,
            force_transparent,
            texture: None,
            mask_texture: None,
            built_key: None,
            seen_key: None,
            changed_at: Instant::now(),
            pending: None,
        }
    }

    /// 現在の文書・書き出し設定に応じたテクスチャ ID を返す（変更があったときだけ再ラスタライズ）。
    pub fn texture_id(
        &mut self,
        ctx: &egui::Context,
        rev: u64,
        doc: &Document,
        cells: &[Cell],
        opts: &ExportOptions,
    ) -> Option<egui::TextureId> {
        self.ensure_textures(ctx, rev, doc, cells, opts);
        self.texture.as_ref().map(|t| t.id())
    }

    /// 仕上がりテクスチャと単色シルエット用白マスクテクスチャのペアを返す。
    pub fn textures(
        &mut self,
        ctx: &egui::Context,
        rev: u64,
        doc: &Document,
        cells: &[Cell],
        opts: &ExportOptions,
    ) -> (Option<egui::TextureId>, Option<egui::TextureId>) {
        self.ensure_textures(ctx, rev, doc, cells, opts);
        (
            self.texture.as_ref().map(|t| t.id()),
            self.mask_texture.as_ref().map(|t| t.id()),
        )
    }

    fn ensure_textures(
        &mut self,
        ctx: &egui::Context,
        rev: u64,
        doc: &Document,
        cells: &[Cell],
        opts: &ExportOptions,
    ) {
        let effective_bg = if self.force_transparent {
            Background::Transparent
        } else {
            doc.background
        };
        let key: PreviewKey = (
            rev,
            doc.grid.clone(),
            effective_bg,
            *opts,
            doc.corner_overrides.clone(),
            self.tex_size,
        );
        if self.seen_key.as_ref() != Some(&key) {
            self.seen_key = Some(key.clone());
            self.changed_at = Instant::now();
        }

        // 別スレッドの結果を受け取る
        if let Some((pending_key, rx)) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    let pending_key = pending_key.clone();
                    let pending_bg = pending_key.2;
                    self.pending = None;
                    match result {
                        Ok((side, rgba)) => {
                            self.upload(ctx, side, &rgba, pending_bg);
                            self.built_key = Some(pending_key);
                        }
                        Err(e) => {
                            eprintln!("プレビューのバックグラウンド描画に失敗しました: {e}");
                        }
                    }
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
                Err(TryRecvError::Disconnected) => self.pending = None,
            }
        }

        if self.built_key.as_ref() != Some(&key) && self.pending.is_none() {
            let tex_size = self.tex_size;
            if cells.len() <= SYNC_PREVIEW_MAX_CELLS {
                let mut transparent_doc = doc.clone();
                transparent_doc.background = Background::Transparent;
                match render_rgba_premultiplied_with_options(
                    &transparent_doc,
                    cells,
                    tex_size,
                    opts,
                ) {
                    Ok((side, rgba)) => {
                        self.upload(ctx, side, &rgba, effective_bg);
                        self.built_key = Some(key);
                    }
                    Err(e) => {
                        eprintln!("プレビューの描画に失敗しました: {e}");
                    }
                }
            } else if self.changed_at.elapsed() >= PREVIEW_DEBOUNCE {
                let (tx, rx) = mpsc::channel();
                let mut transparent_doc = doc.clone();
                transparent_doc.background = Background::Transparent;
                let cells = cells.to_vec();
                let opts = *opts;
                let repaint = ctx.clone();
                std::thread::spawn(move || {
                    let result = render_rgba_premultiplied_with_options(
                        &transparent_doc,
                        &cells,
                        tex_size,
                        &opts,
                    );
                    let _ = tx.send(result);
                    repaint.request_repaint();
                });
                self.pending = Some((key, rx));
            } else {
                ctx.request_repaint_after(PREVIEW_DEBOUNCE.saturating_sub(self.changed_at.elapsed()));
            }
        }
    }

    fn upload(&mut self, ctx: &egui::Context, side: u32, fg_rgba: &[u8], bg: Background) {
        // 1. 背景合成済みの仕上がりテクスチャ
        let composed: Vec<u8> = match bg {
            Background::Transparent => fg_rgba.to_vec(),
            Background::White | Background::Black => {
                let bg_v: u32 = if bg == Background::White { 255 } else { 0 };
                let mut out = Vec::with_capacity(fg_rgba.len());
                for px in fg_rgba.as_chunks::<4>().0 {
                    let inv_a = 255 - px[3] as u32;
                    let r = (px[0] as u32 + (bg_v * inv_a) / 255).min(255) as u8;
                    let g = (px[1] as u32 + (bg_v * inv_a) / 255).min(255) as u8;
                    let b = (px[2] as u32 + (bg_v * inv_a) / 255).min(255) as u8;
                    out.extend_from_slice(&[r, g, b, 255]);
                }
                out
            }
        };
        let img =
            egui::ColorImage::from_rgba_premultiplied([side as usize, side as usize], &composed);
        match &mut self.texture {
            Some(handle) => handle.set(img, egui::TextureOptions::LINEAR),
            None => {
                let name = format!("export_finish_preview_{}_{}", self.tex_size, self.force_transparent);
                self.texture = Some(ctx.load_texture(name, img, egui::TextureOptions::LINEAR));
            }
        }

        // 2. 単色シルエット用白マスク（force_transparent のキャンバス用は不要）
        if !self.force_transparent {
            let mut mask = Vec::with_capacity(fg_rgba.len());
            for px in fg_rgba.as_chunks::<4>().0 {
                let a = px[3];
                mask.extend_from_slice(&[a, a, a, a]);
            }
            let mask_img =
                egui::ColorImage::from_rgba_premultiplied([side as usize, side as usize], &mask);
            match &mut self.mask_texture {
                Some(handle) => handle.set(mask_img, egui::TextureOptions::LINEAR),
                None => {
                    let name = format!("export_finish_mask_{}", self.tex_size);
                    self.mask_texture =
                        Some(ctx.load_texture(name, mask_img, egui::TextureOptions::LINEAR));
                }
            }
        }
    }
}

/// プレビュー詳細ウィンドウの状態。
pub struct PreviewWindow {
    pub open: bool,
    pub brand_name: String,
    pub tagline: String,
}

impl Default for PreviewWindow {
    fn default() -> Self {
        Self {
            open: false,
            brand_name: "Grid-Mon".to_string(),
            tagline: "GEOMETRIC LOGO".to_string(),
        }
    }
}

/// 仕上がりテクスチャを指定の背景・角丸枠・ティント色で描画し、クリックされたら true を返す。
pub fn draw_textured_preview_tinted(
    ui: &mut egui::Ui,
    size: f32,
    tex_id: Option<egui::TextureId>,
    bg_color: Color32,
    tint: Color32,
    rounding: f32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
    let painter = ui.painter_at(rect);
    let cr = CornerRadius::same(rounding.round().clamp(0.0, 255.0) as u8);
    painter.rect_filled(rect, cr, bg_color);

    if let Some(tex) = tex_id {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        // 角丸枠のときは内側に少し余白を持たせて自然に収める
        let inset = if rounding > size * 0.25 {
            size * 0.1
        } else if rounding > 4.0 {
            size * 0.06
        } else {
            0.0
        };
        let img_rect = rect.shrink(inset);
        painter.image(tex, img_rect, uv, tint);
    }

    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(
            if resp.hovered() { 1.5 } else { 1.0 },
            if resp.hovered() {
                Color32::from_rgb(56, 189, 248)
            } else {
                Color32::from_gray(85)
            },
        ),
        egui::StrokeKind::Inside,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("クリックで拡大プレビューを開く")
        .clicked()
}

/// 仕上がりテクスチャを指定の背景・角丸枠で描画する。
pub fn draw_textured_preview(
    ui: &mut egui::Ui,
    size: f32,
    tex_id: Option<egui::TextureId>,
    bg_color: Color32,
    rounding: f32,
) -> bool {
    draw_textured_preview_tinted(ui, size, tex_id, bg_color, Color32::WHITE, rounding)
}

/// アイコン枠・ロックアッププレビューウィンドウを描画する。
pub fn show_preview_window(
    ctx: &egui::Context,
    win: &mut PreviewWindow,
    tex_id: Option<egui::TextureId>,
) {
    if !win.open {
        return;
    }
    let mut open = win.open;
    egui::Window::new("仕上がり・アイコン枠・ロックアッププレビュー")
        .open(&mut open)
        .resizable(true)
        .default_width(500.0)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.small("書き出し設定（角丸・セルの隙間・余白トリム）を反映した実際の仕上がりを確認できます。");
            ui.add_space(6.0);

            // 1. アイコン枠（白地・黒地）
            ui.strong("アプリアイコン・SNS アイコン枠");
            ui.add_space(4.0);
            for (row_label, bg) in [
                ("ライト背景", Color32::from_rgb(248, 250, 252)),
                ("ダーク背景", Color32::from_rgb(15, 23, 42)),
            ] {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(68.0, 64.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.small(row_label);
                        },
                    );
                    for (label, rounding) in [
                        ("正方形", 2.0_f32),
                        ("角丸四角", 15.0_f32),
                        ("円形", 32.0_f32),
                    ] {
                        ui.vertical(|ui| {
                            draw_textured_preview(ui, 64.0, tex_id, bg, rounding);
                            ui.small(label);
                        });
                        ui.add_space(8.0);
                    }
                    ui.vertical(|ui| {
                        ui.add_space(16.0);
                        draw_textured_preview(ui, 32.0, tex_id, bg, 8.0);
                        ui.small("32px");
                    });
                });
                ui.add_space(4.0);
            }

            ui.separator();

            // 2. ロックアップ（ロゴ＋テキスト）
            ui.strong("ロゴ＋テキスト（ロックアップ）");
            ui.horizontal(|ui| {
                ui.small("ブランド名:");
                ui.add(egui::TextEdit::singleline(&mut win.brand_name).desired_width(140.0));
                ui.small("サブ:");
                ui.add(egui::TextEdit::singleline(&mut win.tagline).desired_width(140.0));
            });
            ui.add_space(6.0);

            egui::Grid::new("lockup_grid")
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    // 横並び（ライト / ダーク）
                    draw_horizontal_lockup(
                        ui,
                        tex_id,
                        &win.brand_name,
                        &win.tagline,
                        Color32::from_rgb(248, 250, 252),
                        Color32::from_rgb(15, 23, 42),
                        Color32::from_rgb(100, 116, 139),
                    );
                    draw_horizontal_lockup(
                        ui,
                        tex_id,
                        &win.brand_name,
                        &win.tagline,
                        Color32::from_rgb(15, 23, 42),
                        Color32::from_rgb(248, 250, 252),
                        Color32::from_rgb(148, 163, 184),
                    );
                    ui.end_row();

                    // 縦積み（ライト / ダーク）
                    draw_vertical_lockup(
                        ui,
                        tex_id,
                        &win.brand_name,
                        &win.tagline,
                        Color32::from_rgb(248, 250, 252),
                        Color32::from_rgb(15, 23, 42),
                        Color32::from_rgb(100, 116, 139),
                    );
                    draw_vertical_lockup(
                        ui,
                        tex_id,
                        &win.brand_name,
                        &win.tagline,
                        Color32::from_rgb(15, 23, 42),
                        Color32::from_rgb(248, 250, 252),
                        Color32::from_rgb(148, 163, 184),
                    );
                });
        });
    win.open = open;
}

fn draw_horizontal_lockup(
    ui: &mut egui::Ui,
    tex_id: Option<egui::TextureId>,
    brand: &str,
    tagline: &str,
    bg: Color32,
    fg: Color32,
    sub_fg: Color32,
) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(1.0, Color32::from_gray(85)))
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_min_width(210.0);
            ui.horizontal(|ui| {
                if let Some(tex) = tex_id {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
                    ui.painter().image(
                        tex,
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new(brand).size(18.0).strong().color(fg));
                    if !tagline.trim().is_empty() {
                        ui.label(egui::RichText::new(tagline).size(10.0).color(sub_fg));
                    }
                });
            });
        });
}

fn draw_vertical_lockup(
    ui: &mut egui::Ui,
    tex_id: Option<egui::TextureId>,
    brand: &str,
    tagline: &str,
    bg: Color32,
    fg: Color32,
    sub_fg: Color32,
) {
    egui::Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .stroke(Stroke::new(1.0, Color32::from_gray(85)))
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_min_width(210.0);
            ui.vertical_centered(|ui| {
                if let Some(tex) = tex_id {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), egui::Sense::hover());
                    ui.painter().image(
                        tex,
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                ui.add_space(4.0);
                ui.label(egui::RichText::new(brand).size(16.0).strong().color(fg));
                if !tagline.trim().is_empty() {
                    ui.label(egui::RichText::new(tagline).size(9.5).color(sub_fg));
                }
            });
        });
}
