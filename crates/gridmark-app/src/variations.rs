//! 配色バリエーション比較ウィンドウ（反転・グレースケール・色相回転・明度違いを並べて比較し、適用できる）。

use eframe::egui::{self, Color32};
use gridmark_core::color::{ColorVariation, apply_variation};
use gridmark_core::document::{Background, Document};
use gridmark_core::geometry::CellRenderMesh;
use gridmark_core::grids::Cell;

use crate::panel::draw_mini_preview;

const VARIATIONS: [(&str, ColorVariation); 8] = [
    ("反転", ColorVariation::Invert),
    ("グレースケール", ColorVariation::Grayscale),
    ("色相 +60°", ColorVariation::HueShift(60.0)),
    ("色相 +120°", ColorVariation::HueShift(120.0)),
    ("色相 +180°", ColorVariation::HueShift(180.0)),
    ("色相 +240°", ColorVariation::HueShift(240.0)),
    ("明るく", ColorVariation::Lightness(0.15)),
    ("暗く", ColorVariation::Lightness(-0.15)),
];

const PREVIEW_SIZE: f32 = 120.0;

fn background_color(bg: Background) -> Color32 {
    match bg {
        Background::Transparent => Color32::from_rgb(38, 42, 50),
        Background::White => Color32::WHITE,
        Background::Black => Color32::BLACK,
    }
}

/// ウィンドウを表示し、「適用」が押されたバリエーションを返す。
pub fn show_variations_window(
    ctx: &egui::Context,
    open: &mut bool,
    doc: &Document,
    cells: &[Cell],
    meshes: &[CellRenderMesh],
) -> Option<ColorVariation> {
    let mut chosen = None;
    let bg = background_color(doc.background);
    egui::Window::new("配色バリエーション")
        .open(open)
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.label("編集中のレイヤーの配色違いを比較できます。「適用」で反映（元に戻す可）。");
            ui.add_space(6.0);
            egui::Grid::new("variation_grid")
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    // 先頭は元の配色
                    ui.vertical(|ui| {
                        draw_mini_preview(ui, PREVIEW_SIZE, doc, cells, meshes, bg, None);
                        ui.small("元の配色");
                    });
                    for (i, (label, variation)) in VARIATIONS.iter().enumerate() {
                        let mut varied = doc.clone();
                        varied.fills = apply_variation(&doc.fills, cells, *variation);
                        ui.vertical(|ui| {
                            draw_mini_preview(ui, PREVIEW_SIZE, &varied, cells, meshes, bg, None);
                            ui.horizontal(|ui| {
                                ui.small(*label);
                                if ui.small_button("適用").clicked() {
                                    chosen = Some(*variation);
                                }
                            });
                        });
                        if (i + 2) % 3 == 0 {
                            ui.end_row();
                        }
                    }
                });
        });
    chosen
}
