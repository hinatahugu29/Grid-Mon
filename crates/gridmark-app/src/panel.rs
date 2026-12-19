//! 右側操作パネルの UI 構築。

use eframe::egui::{self, Color32, Stroke, Vec2};
use gridmark_core::document::{Background, Document, Symmetry};
use gridmark_core::geometry::{format_hex_color, parse_hex_color};
use gridmark_core::grids::{GridParams, GridType};

use crate::i18n;

/// パレット 10 色。
pub const PALETTE: [&str; 10] = [
    "#2dd4bf", // 1: ティール
    "#38bdf8", // 2: スカイブルー
    "#6366f1", // 3: インディゴ
    "#a855f7", // 4: パープル
    "#ec4899", // 5: ピンク
    "#ef4444", // 6: レッド
    "#f97316", // 7: オレンジ
    "#f59e0b", // 8: アンバー
    "#f8fafc", // 9: ホワイト系
    "#0f172a", // 0: ダークスレート
];

/// パネル上のユーザー操作で発生したアクション。
#[derive(Debug, Default)]
pub struct PanelActions {
    pub grid_changed: bool,
    pub doc_changed: bool,
    pub reset_view: bool,
    pub undo: bool,
    pub redo: bool,
    pub clear_grid: bool,
    pub export_svg: bool,
    pub copy_svg: bool,
    pub export_png: bool,
}

/// パネル描画に必要な状態参照。
pub struct PanelState<'a> {
    pub doc: &'a mut Document,
    pub active_color_rgb: &'a mut [u8; 3],
    pub eraser_mode: &'a mut bool,
    pub show_grid_lines: &'a mut bool,
    pub merge_same_color_svg: &'a mut bool,
    pub zoom: f32,
    pub can_undo: bool,
    pub can_redo: bool,
    pub cell_count: usize,
    pub filled_count: usize,
    pub status_message: Option<&'a str>,
}

/// 右側操作パネルを描画する。
/// セクション順: グリッド種別 -> 密度 -> 色 -> 対称 -> 背景 -> 表示 -> 編集 -> 書き出し
pub fn show_panel(ui: &mut egui::Ui, state: &mut PanelState<'_>) -> PanelActions {
    let mut actions = PanelActions::default();

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;

        // 1. グリッド種別
        section_heading(ui, i18n::SEC_GRID_TYPE);
        ui.horizontal_wrapped(|ui| {
            for gt in GridType::ALL {
                let selected = state.doc.grid.grid_type == gt;
                if ui
                    .selectable_label(selected, i18n::grid_type_label(gt))
                    .clicked()
                    && !selected
                {
                    state.doc.grid.grid_type = gt;
                    actions.grid_changed = true;
                    actions.doc_changed = true;
                }
            }
        });
        ui.separator();

        // 2. 密度
        section_heading(ui, i18n::SEC_DENSITY);
        let prev_density = state.doc.grid.density;
        ui.add(
            egui::Slider::new(
                &mut state.doc.grid.density,
                GridParams::MIN_DENSITY..=GridParams::MAX_DENSITY,
            )
            .step_by(1.0),
        );
        if state.doc.grid.density != prev_density {
            actions.grid_changed = true;
            actions.doc_changed = true;
        }
        ui.separator();

        // 3. 色
        section_heading(ui, i18n::SEC_COLOR);
        ui.horizontal(|ui| {
            if ui
                .selectable_label(!*state.eraser_mode, i18n::TOOL_BRUSH)
                .clicked()
            {
                *state.eraser_mode = false;
            }
            if ui
                .selectable_label(*state.eraser_mode, i18n::TOOL_ERASER)
                .clicked()
            {
                *state.eraser_mode = true;
            }
        });

        let active_hex = format_hex_color(*state.active_color_rgb);
        egui::Grid::new("palette_grid")
            .spacing(Vec2::splat(6.0))
            .show(ui, |ui| {
                for (i, hex) in PALETTE.iter().enumerate() {
                    let Some([r, g, b, _]) = parse_hex_color(hex) else {
                        continue;
                    };
                    let color = Color32::from_rgb(r, g, b);
                    let is_selected = !*state.eraser_mode && active_hex.eq_ignore_ascii_case(hex);
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
                    ui.painter().rect_filled(rect, 4.0, color);
                    let stroke = if is_selected {
                        Stroke::new(2.5, Color32::WHITE)
                    } else {
                        Stroke::new(1.0, Color32::from_gray(90))
                    };
                    ui.painter()
                        .rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Inside);

                    let key_label = if i == 9 { 0 } else { i + 1 };
                    let resp = resp.on_hover_text(format!("{hex} (キー: {key_label})"));

                    if resp.clicked() {
                        *state.active_color_rgb = [r, g, b];
                        *state.eraser_mode = false;
                    }
                    if (i + 1) % 5 == 0 {
                        ui.end_row();
                    }
                }
            });

        ui.horizontal(|ui| {
            ui.label(i18n::LABEL_CUSTOM_COLOR);
            if ui
                .color_edit_button_srgb(state.active_color_rgb)
                .changed()
            {
                *state.eraser_mode = false;
            }
            ui.monospace(format_hex_color(*state.active_color_rgb));
        });
        ui.separator();

        // 4. 対称
        section_heading(ui, i18n::SEC_SYMMETRY);
        ui.horizontal_wrapped(|ui| {
            for sym in Symmetry::ALL {
                let selected = state.doc.symmetry == sym;
                if ui
                    .selectable_label(selected, i18n::symmetry_label(sym))
                    .clicked()
                    && !selected
                {
                    state.doc.symmetry = sym;
                    actions.doc_changed = true;
                }
            }
        });
        ui.separator();

        // 5. 背景
        section_heading(ui, i18n::SEC_BACKGROUND);
        ui.horizontal(|ui| {
            for bg in Background::ALL {
                let selected = state.doc.background == bg;
                if ui
                    .selectable_label(selected, i18n::background_label(bg))
                    .clicked()
                    && !selected
                {
                    state.doc.background = bg;
                    actions.doc_changed = true;
                }
            }
        });
        ui.separator();

        // 6. 表示
        section_heading(ui, i18n::SEC_DISPLAY);
        ui.checkbox(state.show_grid_lines, i18n::LABEL_SHOW_GRID_LINES);
        ui.horizontal(|ui| {
            ui.label(format!("ズーム: {:.0}%", state.zoom * 100.0));
            if ui.small_button(i18n::BTN_RESET_VIEW).clicked() {
                actions.reset_view = true;
            }
        });
        ui.separator();

        // 7. 編集
        section_heading(ui, i18n::SEC_EDIT);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(state.can_undo, egui::Button::new(i18n::BTN_UNDO))
                .clicked()
            {
                actions.undo = true;
            }
            if ui
                .add_enabled(state.can_redo, egui::Button::new(i18n::BTN_REDO))
                .clicked()
            {
                actions.redo = true;
            }
            if ui.button(i18n::BTN_CLEAR).clicked() {
                actions.clear_grid = true;
            }
        });
        ui.separator();

        // 8. 書き出し
        section_heading(ui, i18n::SEC_EXPORT);
        ui.checkbox(state.merge_same_color_svg, i18n::LABEL_MERGE_SVG);
        ui.horizontal_wrapped(|ui| {
            if ui.button(i18n::BTN_EXPORT_SVG).clicked() {
                actions.export_svg = true;
            }
            if ui.button(i18n::BTN_COPY_SVG).clicked() {
                actions.copy_svg = true;
            }
            if ui.button(i18n::BTN_EXPORT_PNG).clicked() {
                actions.export_png = true;
            }
        });
        ui.separator();

        // 情報・ステータス
        ui.small(format!(
            "セル数: {} / 塗り済み: {}",
            state.cell_count, state.filled_count
        ));
        if let Some(msg) = state.status_message {
            ui.add_space(4.0);
            ui.colored_label(Color32::from_rgb(148, 226, 213), msg);
        }
    });

    actions
}

fn section_heading(ui: &mut egui::Ui, title: &str) {
    ui.strong(title);
}
