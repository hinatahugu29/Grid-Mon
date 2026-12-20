//! Grid-Mon デスクトップアプリのエントリポイント。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autosave;
mod canvas;
mod gallery;
mod generator_window;
mod i18n;
mod panel;
mod preview_window;
mod recipe_window;
mod render_cache;
mod settings;
mod snapshots;
mod underlay;
mod variations;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(i18n::APP_TITLE)
            .with_inner_size([1120.0, 820.0])
            .with_min_inner_size([760.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        i18n::APP_TITLE,
        options,
        Box::new(|cc| Ok(Box::new(app::GridMarkApp::new(cc)))),
    )
}
