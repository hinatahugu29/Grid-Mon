//! 案の比較用スナップショット（簡易ブックマーク）ウィンドウ。

use eframe::egui::{self, Color32};
use gridmark_core::document::{Background, Document};
use gridmark_core::geometry::{CellRenderMesh, build_cell_meshes};
use gridmark_core::grids::{Cell, generate_cells};

use crate::i18n;
use crate::panel::draw_mini_preview;

/// 保存可能なスナップショットの最大件数。
pub const MAX_SNAPSHOTS: usize = 12;

const PREVIEW_SIZE: f32 = 112.0;

pub struct Snapshot {
    pub name: String,
    pub doc: Document,
    cells: Vec<Cell>,
    meshes: Vec<CellRenderMesh>,
}

impl Snapshot {
    pub fn new(name: String, doc: Document) -> Self {
        let cells = generate_cells(&doc.grid);
        let meshes = build_cell_meshes(&cells);
        Self {
            name,
            doc,
            cells,
            meshes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotAction {
    SaveCurrent,
    Restore(usize),
    Delete(usize),
}

fn bg_color(bg: Background) -> Color32 {
    match bg {
        Background::Transparent => Color32::from_rgb(38, 42, 50),
        Background::White => Color32::WHITE,
        Background::Black => Color32::BLACK,
    }
}

/// スナップショット比較ウィンドウを描画し、発生したアクションを返す。
pub fn show_snapshots_window(
    ctx: &egui::Context,
    open: &mut bool,
    snapshots: &mut [Snapshot],
    current_doc: &Document,
) -> Option<SnapshotAction> {
    let mut action = None;
    egui::Window::new("案の比較（スナップショット）")
        .open(open)
        .resizable(true)
        .default_width(440.0)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.label("試作中の案を保存して並べて見比べられます（最大 12 件・切替は元に戻す可）。");
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        snapshots.len() < MAX_SNAPSHOTS,
                        egui::Button::new("現在の状態を保存"),
                    )
                    .clicked()
                {
                    action = Some(SnapshotAction::SaveCurrent);
                }
                ui.small(format!("{} / {} 件", snapshots.len(), MAX_SNAPSHOTS));
            });
            ui.separator();

            if snapshots.is_empty() {
                ui.add_space(12.0);
                ui.weak("まだスナップショットがありません。「現在の状態を保存」で案を記録できます。");
                ui.add_space(12.0);
                return;
            }

            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                egui::Grid::new("snapshots_grid")
                    .spacing([12.0, 12.0])
                    .show(ui, |ui| {
                        for (i, snap) in snapshots.iter_mut().enumerate() {
                            let is_same = &snap.doc == current_doc;
                            ui.vertical(|ui| {
                                draw_mini_preview(
                                    ui,
                                    PREVIEW_SIZE,
                                    &snap.doc,
                                    &snap.cells,
                                    &snap.meshes,
                                    bg_color(snap.doc.background),
                                    None,
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut snap.name)
                                        .desired_width(PREVIEW_SIZE),
                                );
                                ui.small(format!(
                                    "{} ({}){}",
                                    i18n::grid_type_label(snap.doc.grid.grid_type),
                                    snap.doc.grid.density,
                                    if is_same { " ・現在" } else { "" }
                                ));
                                ui.horizontal(|ui| {
                                    if ui.small_button("切替").clicked() {
                                        action = Some(SnapshotAction::Restore(i));
                                    }
                                    if ui.small_button("削除").clicked() {
                                        action = Some(SnapshotAction::Delete(i));
                                    }
                                });
                            });
                            if (i + 1) % 3 == 0 {
                                ui.end_row();
                            }
                        }
                    });
            });
        });
    action
}
