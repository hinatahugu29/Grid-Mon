//! スターターテンプレート（作例レシピ）ギャラリーウィンドウ。

use eframe::egui::{self, Color32};
use gridmark_core::document::{Background, Document};
use gridmark_core::geometry::{CellRenderMesh, build_cell_meshes};
use gridmark_core::grids::{Cell, generate_cells};
use gridmark_core::script::{Recipe, apply_recipe};

use crate::i18n;
use crate::panel::draw_mini_preview;

const PREVIEW_SIZE: f32 = 112.0;

struct TemplateDef {
    name: &'static str,
    description: &'static str,
    recipe_json: &'static str,
}

const TEMPLATES: &[TemplateDef] = &[
    TemplateDef {
        name: "盾のエンブレム",
        description: "左右対称・四角グリッドの王道クレスト",
        recipe_json: include_str!("../../../examples/recipes/shield.json"),
    },
    TemplateDef {
        name: "雪の結晶",
        description: "六角形＋万華鏡 6 の対称結晶マーク",
        recipe_json: include_str!("../../../examples/recipes/snowflake.json"),
    },
    TemplateDef {
        name: "太陽の紋章",
        description: "放射グリッド＋8 回回転のサンバースト",
        recipe_json: include_str!("../../../examples/recipes/sun.json"),
    },
    TemplateDef {
        name: "立体キューブ",
        description: "アイソメトリック 3D 風の幾何学ロゴ",
        recipe_json: r##"{
          "grid": {"type": "iso", "density": 8},
          "symmetry": "none",
          "background": "transparent",
          "ops": [
            {"op": "circle", "center": [0.5, 0.5], "radius": 0.34, "color": "#38bdf8"},
            {"op": "rect", "from": [0.5, 0.5], "to": [0.85, 0.85], "color": "#1e3a8a"},
            {"op": "rect", "from": [0.15, 0.5], "to": [0.5, 0.85], "color": "#2dd4bf"},
            {"op": "circle", "center": [0.5, 0.5], "radius": 0.14, "color": "#f8fafc"}
          ]
        }"##,
    },
    TemplateDef {
        name: "バウハウス・アイ",
        description: "円 in 四角グリッドのモダン幾何学",
        recipe_json: r##"{
          "grid": {"type": "circleinsquare", "density": 6},
          "symmetry": "both",
          "background": "white",
          "ops": [
            {"op": "rect", "from": [0.15, 0.15], "to": [0.5, 0.5], "color": "#0f172a"},
            {"op": "circle", "center": [0.5, 0.5], "radius": 0.32, "color": "#ef4444"},
            {"op": "circle", "center": [0.5, 0.5], "radius": 0.16, "color": "#facc15"}
          ]
        }"##,
    },
    TemplateDef {
        name: "ダイヤモンド星章",
        description: "45° 回転格子＋万華鏡 4 のシャープな紋章",
        recipe_json: r##"{
          "grid": {"type": "diamond", "density": 10},
          "symmetry": "kaleido4",
          "background": "black",
          "ops": [
            {"op": "line", "points": [[0.5, 0.12], [0.5, 0.5]], "color": "#a855f7"},
            {"op": "line", "points": [[0.22, 0.22], [0.42, 0.42]], "color": "#ec4899"},
            {"op": "circle", "center": [0.5, 0.5], "radius": 0.14, "color": "#f8fafc"}
          ]
        }"##,
    },
];

struct BuiltTemplate {
    name: &'static str,
    description: &'static str,
    doc: Document,
    cells: Vec<Cell>,
    meshes: Vec<CellRenderMesh>,
}

/// テンプレートギャラリーの状態（初回オープン時にビルドしてキャッシュ）。
#[derive(Default)]
pub struct GalleryWindow {
    pub open: bool,
    items: Vec<BuiltTemplate>,
}

impl GalleryWindow {
    fn ensure_built(&mut self) {
        if !self.items.is_empty() {
            return;
        }
        for def in TEMPLATES {
            let mut doc = Document::default();
            if let Ok(recipe) = Recipe::from_json_str(def.recipe_json) {
                apply_recipe(&mut doc, &recipe);
            }
            let cells = generate_cells(&doc.grid);
            let meshes = build_cell_meshes(&cells);
            self.items.push(BuiltTemplate {
                name: def.name,
                description: def.description,
                doc,
                cells,
                meshes,
            });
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

/// テンプレートギャラリーを描画し、選ばれた `Document` を返す。
pub fn show_gallery_window(ctx: &egui::Context, win: &mut GalleryWindow) -> Option<Document> {
    if !win.open {
        return None;
    }
    win.ensure_built();
    let mut chosen = None;
    let mut open = win.open;
    egui::Window::new("テンプレートギャラリー")
        .open(&mut open)
        .resizable(true)
        .default_width(440.0)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.label("作例をベースにして制作を始められます（「使う」は元に戻すで取り消し可能）。");
            ui.add_space(6.0);
            egui::Grid::new("template_gallery_grid")
                .spacing([14.0, 12.0])
                .show(ui, |ui| {
                    for (i, item) in win.items.iter().enumerate() {
                        ui.vertical(|ui| {
                            draw_mini_preview(
                                ui,
                                PREVIEW_SIZE,
                                &item.doc,
                                &item.cells,
                                &item.meshes,
                                bg_color(item.doc.background),
                                None,
                            );
                            ui.strong(item.name);
                            ui.small(format!(
                                "{} / 密度 {}",
                                i18n::grid_type_label(item.doc.grid.grid_type),
                                item.doc.grid.density
                            ));
                            if ui
                                .small_button("使う")
                                .on_hover_text(item.description)
                                .clicked()
                            {
                                chosen = Some(item.doc.clone());
                            }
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
