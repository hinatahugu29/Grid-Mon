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

use std::path::PathBuf;

use eframe::egui;
use gridmark_core::document::{Background, Document};
use gridmark_core::export_common::ExportOptions;
use gridmark_core::export_png::render_rgba_premultiplied_with_options;
use gridmark_core::grids::generate_cells;
use gridmark_core::script::{Recipe, apply_recipe};

fn build_window_icon() -> Option<egui::IconData> {
    const ICON_RECIPE: &str = r##"{"grid":{"type":"square","density":8},"symmetry":"none","background":"black","color":"#0f172a","ops":[{"op":"rect","from":[0,0],"to":[1,1]},{"op":"text","legend":{"T":"#2dd4bf","B":"#38bdf8","W":"#f8fafc"},"rows":["........",".TTTTTT.",".T....T.",".T.BB...",".T.BBBW.",".T....B.",".TTBBBB.","........"],"region":[0,0,1,1]}]}"##;
    let recipe = Recipe::from_ai_text(ICON_RECIPE).ok()?;
    let mut doc = Document {
        background: Background::Black,
        ..Document::default()
    };
    apply_recipe(&mut doc, &recipe);
    let cells = generate_cells(&doc.grid);
    let opts = ExportOptions {
        corner: 0.35,
        ..ExportOptions::default()
    };
    let (side, mut rgba) = render_rgba_premultiplied_with_options(&doc, &cells, 64, &opts).ok()?;
    // premultiplied -> unmultiplied RGBA
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a > 0 && a < 255 {
            let inv = 255.0 / a as f32;
            px[0] = (px[0] as f32 * inv).round().min(255.0) as u8;
            px[1] = (px[1] as f32 * inv).round().min(255.0) as u8;
            px[2] = (px[2] as f32 * inv).round().min(255.0) as u8;
        }
    }
    Some(egui::IconData {
        rgba,
        width: side,
        height: side,
    })
}

fn main() -> eframe::Result<()> {
    let initial_path: Option<PathBuf> = std::env::args_os().nth(1).map(PathBuf::from);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(i18n::APP_TITLE)
        .with_inner_size([1120.0, 820.0])
        .with_min_inner_size([760.0, 560.0]);
    if let Some(icon) = build_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        i18n::APP_TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(app::GridMarkApp::new(cc, initial_path)))),
    )
}
