//! 現在のグリッド・対称・パレットからランダムな幾何学マーク案を複数生成して比較するウィンドウ。

use eframe::egui::{self, Color32};
use gridmark_core::document::{Background, Document, Fills, Symmetry};
use gridmark_core::generate::{GenerateOptions, generate_random_mark};
use gridmark_core::geometry::{CellRenderMesh, SpatialIndex};
use gridmark_core::grids::{Cell, GridParams};

use crate::i18n;
use crate::panel::draw_mini_preview;

const CANDIDATE_COUNT: usize = 9;
const PREVIEW_SIZE: f32 = 112.0;

pub struct GeneratorWindow {
    pub open: bool,
    pub seed_base: u64,
    pub fill_ratio: f64,
    candidates: Vec<Fills>,
    cached_grid: Option<GridParams>,
    cached_symmetry: Option<Symmetry>,
    cached_colors: Vec<String>,
    cached_seed: u64,
    cached_ratio_bits: u64,
}

impl Default for GeneratorWindow {
    fn default() -> Self {
        Self {
            open: false,
            seed_base: 1,
            fill_ratio: 0.35,
            candidates: Vec::new(),
            cached_grid: None,
            cached_symmetry: None,
            cached_colors: Vec::new(),
            cached_seed: 0,
            cached_ratio_bits: 0,
        }
    }
}

fn bg_color(bg: Background) -> Color32 {
    match bg {
        Background::Transparent => Color32::from_rgb(38, 42, 50),
        Background::White => Color32::WHITE,
        Background::Black => Color32::BLACK,
    }
}

/// ランダム幾何学マーク生成ウィンドウを描画し、採用された `Fills` を返す。
#[allow(clippy::too_many_arguments)]
pub fn show_generator_window(
    ctx: &egui::Context,
    win: &mut GeneratorWindow,
    doc: &Document,
    cells: &[Cell],
    meshes: &[CellRenderMesh],
    spatial: &SpatialIndex,
    adjacency: &[Vec<usize>],
    palette_colors: &[String],
) -> Option<Fills> {
    if !win.open {
        return None;
    }

    let ratio_bits = win.fill_ratio.to_bits();
    let needs_regen = win.candidates.len() != CANDIDATE_COUNT
        || win.cached_grid.as_ref() != Some(&doc.grid)
        || win.cached_symmetry != Some(doc.symmetry)
        || win.cached_colors != palette_colors
        || win.cached_seed != win.seed_base
        || win.cached_ratio_bits != ratio_bits;

    if needs_regen {
        win.candidates.clear();
        for i in 0..CANDIDATE_COUNT {
            let opts = GenerateOptions {
                seed: win.seed_base.wrapping_mul(31).wrapping_add(i as u64 + 1),
                colors: palette_colors.to_vec(),
                fill_ratio: win.fill_ratio,
            };
            win.candidates
                .push(generate_random_mark(cells, spatial, adjacency, doc.symmetry, &opts));
        }
        win.cached_grid = Some(doc.grid.clone());
        win.cached_symmetry = Some(doc.symmetry);
        win.cached_colors = palette_colors.to_vec();
        win.cached_seed = win.seed_base;
        win.cached_ratio_bits = ratio_bits;
    }

    let mut chosen = None;
    let mut open = win.open;
    let bg = bg_color(doc.background);

    egui::Window::new("ランダム案生成（アイデア出し）")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.label(format!(
                "現在の設定（{}・密度 {}・対称: {}）と選択中パレットで案を生成します。",
                i18n::grid_type_label(doc.grid.grid_type),
                doc.grid.density,
                i18n::symmetry_label(doc.symmetry),
            ));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("別の案を生成").clicked() {
                    win.seed_base = win.seed_base.wrapping_add(1);
                }
                ui.add_space(8.0);
                let mut pct = (win.fill_ratio * 100.0).round() as u32;
                if ui
                    .add(egui::Slider::new(&mut pct, 15..=65).suffix("%").text("塗り量"))
                    .changed()
                {
                    win.fill_ratio = pct as f64 / 100.0;
                }
            });
            ui.separator();

            egui::Grid::new("generator_grid")
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    for (i, fills) in win.candidates.iter().enumerate() {
                        let mut preview_doc = doc.clone();
                        preview_doc.fills = fills.clone();
                        preview_doc.layers.clear();
                        preview_doc.active_layer = 0;
                        ui.vertical(|ui| {
                            draw_mini_preview(ui, PREVIEW_SIZE, &preview_doc, cells, meshes, bg, None);
                            ui.horizontal(|ui| {
                                ui.small(format!("案 {}", i + 1));
                                if ui.small_button("適用").clicked() {
                                    chosen = Some(fills.clone());
                                }
                            });
                        });
                        if (i + 1) % 3 == 0 {
                            ui.end_row();
                        }
                    }
                });
        });
    win.open = open;
    chosen
}
