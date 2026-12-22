//! 終了確認・未保存の確認・ショートカット一覧のダイアログ。

use super::*;

impl GridMarkApp {
    pub(super) fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.dirty && !self.allow_close {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending_action = Some(PendingAction::CloseApp);
            } else {
                self.flush_autosave_now();
            }
        }
    }

    pub(super) fn show_unsaved_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending_action.clone() else {
            return;
        };

        egui::Window::new(i18n::DIALOG_UNSAVED_TITLE)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(i18n::DIALOG_UNSAVED_BODY);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button(i18n::BTN_SAVE_AND_CONTINUE).clicked() && self.save_document(false)
                    {
                        self.pending_action = None;
                        self.execute_action(action.clone(), ctx);
                    }
                    if ui.button(i18n::BTN_DISCARD_AND_CONTINUE).clicked() {
                        self.dirty = false;
                        self.pending_action = None;
                        self.execute_action(action, ctx);
                    }
                    if ui.button(i18n::BTN_CANCEL).clicked() {
                        self.pending_action = None;
                    }
                });
            });
    }

    pub(super) fn show_shortcuts_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_shortcuts_help {
            return;
        }

        let mut open = self.show_shortcuts_help;
        egui::Window::new(i18n::DIALOG_SHORTCUTS_TITLE)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Grid::new("shortcuts_table")
                    .striped(true)
                    .spacing([18.0, 6.0])
                    .show(ui, |ui| {
                        for &(key, desc) in i18n::SHORTCUT_ROWS {
                            ui.monospace(key);
                            ui.label(desc);
                            ui.end_row();
                        }
                    });
                ui.add_space(10.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(i18n::BTN_CLOSE).clicked() {
                        self.show_shortcuts_help = false;
                    }
                });
            });
        if !open {
            self.show_shortcuts_help = false;
        }
    }
}
