//! キーボードショートカット。

use super::*;

impl GridMarkApp {
    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        // ヘルプウィンドウを Esc で閉じる
        if self.show_shortcuts_help && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_shortcuts_help = false;
            return;
        }

        if ctx.egui_wants_keyboard_input() || self.pending_action.is_some() {
            return;
        }

        let mut act_undo = false;
        let mut act_redo = false;
        let mut act_new = false;
        let mut act_open = false;
        let mut act_save = false;
        let mut act_save_as = false;
        let mut act_export_svg = false;
        let mut act_copy_svg = false;
        let mut act_brush = false;
        let mut act_toggle_eraser = false;
        let mut act_bucket = false;
        let mut act_shape_tool: Option<PaintTool> = None;
        let mut act_toggle_grid = false;
        let mut act_cycle_sym = false;
        let mut act_cycle_bg = false;
        let mut act_density_delta: i32 = 0;
        let mut act_reset_view = false;
        let mut act_zoom_factor: Option<f32> = None;
        let mut act_palette_idx: Option<usize> = None;
        let mut act_toggle_help = false;
        let mut act_select_tool = false;
        let mut act_sel_transform: Option<SelectionTransform> = None;
        let mut act_sel_delete = false;
        let mut act_sel_clear = false;
        let mut act_sel_all = false;
        let mut act_copy = false;
        let mut act_cut = false;
        let mut act_paste = false;
        let mut act_nudge: Option<(f64, f64)> = None;
        let mut act_brush_size_delta: i32 = 0;
        let mut act_fillet_tool = false;
        let mut act_guide_tool = false;
        let mut act_toggle_fillet_preview = false;
        let mut act_paste_underlay = false;
        let selection_active = !self.selection.is_empty();

        ctx.input(|i| {
            let cmd = i.modifiers.command;
            let shift = i.modifiers.shift;
            let alt = i.modifiers.alt;
            let plain = !cmd && !alt;

            // ファイル・編集系 (Ctrl / Cmd)
            if cmd && !shift && i.key_pressed(egui::Key::Z) {
                act_undo = true;
            }
            if (cmd && shift && i.key_pressed(egui::Key::Z)) || (cmd && i.key_pressed(egui::Key::Y))
            {
                act_redo = true;
            }
            // 範囲選択のクリップボード操作
            if cmd && !shift && i.key_pressed(egui::Key::A) {
                act_sel_all = true;
            }
            if cmd && !shift && i.key_pressed(egui::Key::C) {
                act_copy = true;
            }
            if cmd && !shift && i.key_pressed(egui::Key::X) {
                act_cut = true;
            }
            if cmd && !shift && i.key_pressed(egui::Key::V) {
                act_paste = true;
            }
            if plain && selection_active {
                if i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace) {
                    act_sel_delete = true;
                }
                if i.key_pressed(egui::Key::Escape) {
                    act_sel_clear = true;
                }
                if i.key_pressed(egui::Key::H) {
                    act_sel_transform = Some(SelectionTransform::FlipHorizontal);
                }
                if i.key_pressed(egui::Key::V) {
                    act_sel_transform = Some(SelectionTransform::FlipVertical);
                }
                if i.key_pressed(egui::Key::T) {
                    act_sel_transform = Some(if shift {
                        SelectionTransform::RotateCcw
                    } else {
                        SelectionTransform::RotateCw
                    });
                }
                for (key, d) in [
                    (egui::Key::ArrowLeft, (-1.0, 0.0)),
                    (egui::Key::ArrowRight, (1.0, 0.0)),
                    (egui::Key::ArrowUp, (0.0, -1.0)),
                    (egui::Key::ArrowDown, (0.0, 1.0)),
                ] {
                    if i.key_pressed(key) {
                        act_nudge = Some(d);
                    }
                }
            }
            if cmd && !shift && i.key_pressed(egui::Key::N) {
                act_new = true;
            }
            if cmd && !shift && i.key_pressed(egui::Key::O) {
                act_open = true;
            }
            if cmd && !shift && i.key_pressed(egui::Key::S) {
                act_save = true;
            }
            if cmd && shift && i.key_pressed(egui::Key::S) {
                act_save_as = true;
            }
            if cmd && !shift && i.key_pressed(egui::Key::E) {
                act_export_svg = true;
            }
            if cmd && shift && i.key_pressed(egui::Key::C) {
                act_copy_svg = true;
            }
            if cmd && shift && i.key_pressed(egui::Key::V) {
                act_paste_underlay = true;
            }
            if cmd && i.key_pressed(egui::Key::Num0) {
                act_reset_view = true;
            }

            // ズーム (+/-)
            if i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals) {
                act_zoom_factor = Some(1.25);
            }
            if i.key_pressed(egui::Key::Minus) {
                act_zoom_factor = Some(0.8);
            }

            // ヘルプ (F1 または ?)
            if i.key_pressed(egui::Key::F1) || (plain && i.key_pressed(egui::Key::Questionmark)) {
                act_toggle_help = true;
            }

            // 単体キー操作
            if plain && !shift {
                if i.key_pressed(egui::Key::B) {
                    act_brush = true;
                }
                if i.key_pressed(egui::Key::E) {
                    act_toggle_eraser = true;
                }
                if i.key_pressed(egui::Key::F) {
                    act_bucket = true;
                }
                if i.key_pressed(egui::Key::L) {
                    act_shape_tool = Some(PaintTool::Line);
                }
                if i.key_pressed(egui::Key::U) {
                    act_shape_tool = Some(PaintTool::Rect);
                }
                if i.key_pressed(egui::Key::O) {
                    act_shape_tool = Some(PaintTool::Ellipse);
                }
                if i.key_pressed(egui::Key::M) {
                    act_select_tool = true;
                }
                if i.key_pressed(egui::Key::C) {
                    act_fillet_tool = true;
                }
                if i.key_pressed(egui::Key::D) {
                    act_guide_tool = true;
                }
                if i.key_pressed(egui::Key::K) {
                    act_toggle_fillet_preview = true;
                }
                if i.key_pressed(egui::Key::G) {
                    act_toggle_grid = true;
                }
                if i.key_pressed(egui::Key::S) {
                    act_cycle_sym = true;
                }
                if i.key_pressed(egui::Key::Tab) {
                    act_cycle_bg = true;
                }
                if i.key_pressed(egui::Key::R) {
                    act_reset_view = true;
                }
                if i.key_pressed(egui::Key::OpenBracket) {
                    act_density_delta -= 1;
                }
                if i.key_pressed(egui::Key::CloseBracket) {
                    act_density_delta += 1;
                }
                if i.key_pressed(egui::Key::Comma) {
                    act_brush_size_delta -= 1;
                }
                if i.key_pressed(egui::Key::Period) {
                    act_brush_size_delta += 1;
                }

                // パレット 1..9, 0
                let num_keys = [
                    (egui::Key::Num1, 0),
                    (egui::Key::Num2, 1),
                    (egui::Key::Num3, 2),
                    (egui::Key::Num4, 3),
                    (egui::Key::Num5, 4),
                    (egui::Key::Num6, 5),
                    (egui::Key::Num7, 6),
                    (egui::Key::Num8, 7),
                    (egui::Key::Num9, 8),
                    (egui::Key::Num0, 9),
                ];
                for (key, idx) in num_keys {
                    if i.key_pressed(key) {
                        act_palette_idx = Some(idx);
                    }
                }
            }
        });

        if act_toggle_help {
            self.show_shortcuts_help = !self.show_shortcuts_help;
        }
        if act_undo {
            self.undo();
        }
        if act_redo {
            self.redo();
        }
        if act_new {
            self.request_action(PendingAction::NewDocument, ctx);
        }
        if act_open {
            self.request_action(PendingAction::OpenDocument, ctx);
        }
        if act_save {
            self.save_document(false);
        }
        if act_save_as {
            self.save_document(true);
        }
        if act_export_svg {
            self.export_svg();
        }
        if act_copy_svg {
            self.copy_svg_to_clipboard(ctx);
        }
        if act_paste_underlay {
            self.paste_underlay_from_clipboard(ctx);
        }
        if act_brush {
            self.tool = PaintTool::Brush;
        }
        if act_toggle_eraser {
            self.tool = if self.tool == PaintTool::Eraser {
                PaintTool::Brush
            } else {
                PaintTool::Eraser
            };
        }
        if act_bucket {
            self.tool = PaintTool::Bucket;
        }
        if let Some(tool) = act_shape_tool {
            self.tool = tool;
        }
        if act_toggle_grid {
            self.show_grid_lines = !self.show_grid_lines;
        }
        if act_fillet_tool {
            self.tool = PaintTool::Fillet;
        }
        if act_guide_tool {
            self.tool = PaintTool::Guide;
        }
        if act_toggle_fillet_preview {
            self.show_fillet_preview = !self.show_fillet_preview;
        }
        if act_cycle_sym {
            self.cycle_symmetry();
        }
        if act_cycle_bg {
            self.cycle_background();
        }
        if act_density_delta != 0 {
            self.adjust_density(act_density_delta);
        }
        if act_brush_size_delta != 0 {
            self.adjust_brush_size(act_brush_size_delta);
        }
        if act_reset_view {
            self.view.reset();
        }
        if let Some(factor) = act_zoom_factor {
            self.view.zoom_by(factor);
        }
        if let Some(idx) = act_palette_idx {
            self.select_palette_index(idx);
        }
        if act_select_tool {
            self.tool = PaintTool::Select;
        }
        if act_sel_all {
            self.select_all();
        }
        if act_copy {
            self.copy_selection(false);
        }
        if act_cut {
            self.copy_selection(true);
        }
        if act_paste {
            self.paste();
        }
        if act_sel_delete {
            self.delete_selection();
        }
        if act_sel_clear {
            self.selection.clear();
        }
        if let Some(tf) = act_sel_transform {
            self.apply_selection_transform(tf);
        }
        if let Some((dx, dy)) = act_nudge {
            self.nudge_selection(dx, dy);
        }
    }
}
