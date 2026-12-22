//! 右側操作パネルの UI 構築。

use eframe::egui::{self, Color32, Mesh, Pos2, Shape, Stroke, Vec2};
use gridmark_core::CANVAS_SIZE;
use gridmark_core::arrangement::GuidePreset;
use gridmark_core::brush::{MAX_BRUSH_SIZE, MIN_BRUSH_SIZE};
use gridmark_core::document::{Background, Document, MAX_LAYERS, Symmetry};
use gridmark_core::export_common::{
    CornerStyle, CornerTarget, MAX_CORNER, MAX_GAP, MAX_PADDING, SmoothMode, SmoothScope,
};
use gridmark_core::geometry::{CellRenderMesh, format_hex_color, parse_hex_color};
use gridmark_core::grids::{Cell, GridParams, GridType};

use gridmark_core::color::harmony_suggestions;
use gridmark_core::selection::SelectionTransform;

use crate::canvas::{GuideToolKind, PaintTool};
use crate::i18n;
use crate::preview_window::{draw_textured_preview, draw_textured_preview_tinted};
use crate::settings::CustomPalette;
use crate::underlay::Underlay;

/// クリックで色を選べる小さな色見本の列を描画し、クリックされた色を返す。
fn swatch_row(ui: &mut egui::Ui, colors: &[([u8; 3], String)], active: [u8; 3]) -> Option<[u8; 3]> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (rgb, tip) in colors {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 3.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            let stroke = if *rgb == active {
                Stroke::new(2.0, Color32::WHITE)
            } else {
                Stroke::new(1.0, Color32::from_gray(90))
            };
            ui.painter()
                .rect_stroke(rect, 3.0, stroke, egui::StrokeKind::Inside);
            if resp.on_hover_text(tip).clicked() {
                picked = Some(*rgb);
            }
        }
    });
    picked
}

/// パレットプリセット定義。
#[derive(Debug, Clone, Copy)]
pub struct PalettePreset {
    pub name: &'static str,
    pub colors: [&'static str; 10],
}

pub const PALETTE_PRESETS: [PalettePreset; 5] = [
    PalettePreset {
        name: "デフォルト",
        colors: [
            "#2dd4bf", "#38bdf8", "#6366f1", "#a855f7", "#ec4899", "#ef4444", "#f97316", "#f59e0b",
            "#f8fafc", "#0f172a",
        ],
    },
    PalettePreset {
        name: "モノクロ",
        colors: [
            "#ffffff", "#e2e8f0", "#cbd5e1", "#94a3b8", "#64748b", "#475569", "#334155", "#1e293b",
            "#0f172a", "#000000",
        ],
    },
    PalettePreset {
        name: "テック",
        colors: [
            "#00f5d4", "#00bbf9", "#3a86ff", "#8338ec", "#ff006e", "#fb5607", "#ffbe0b", "#e2e8f0",
            "#1e293b", "#090d16",
        ],
    },
    PalettePreset {
        name: "アース",
        colors: [
            "#264653", "#2a9d8f", "#e9c46a", "#f4a261", "#e76f51", "#606c38", "#283618", "#dda15e",
            "#fefae0", "#3d2c2e",
        ],
    },
    PalettePreset {
        name: "パステル",
        colors: [
            "#9bf6ff", "#a0c4ff", "#bdb2ff", "#ffc6ff", "#ffadad", "#ffd6a5", "#fdffb6", "#caffbf",
            "#ffffff", "#4a4e69",
        ],
    },
];

/// ミニプレビュー共通の背景色。
pub fn background_color(bg: Background) -> Color32 {
    match bg {
        Background::Transparent => Color32::from_rgb(38, 42, 50),
        Background::White => Color32::WHITE,
        Background::Black => Color32::BLACK,
    }
}

/// パネル上のユーザー操作で発生したアクション。
#[derive(Debug, Default)]
pub struct PanelActions {
    /// ペン（false）または消しゴム（true）の太さの変更。
    pub set_tool_size: Option<(bool, u8)>,
    /// 密度スライダーをドラッグ中か（ドラッグ中の連続変更を 1 回の Undo にまとめる）。
    pub density_dragging: bool,
    pub doc_changed: bool,
    pub reset_view: bool,
    pub replace_color: Option<(String, String)>,
    pub undo: bool,
    pub redo: bool,
    pub clear_grid: bool,
    pub export_svg: bool,
    pub copy_svg: bool,
    pub export_png: bool,
    pub copy_png: bool,
    pub copy_json: bool,
    pub export_favicon: bool,
    pub export_kit: bool,
    pub selection_transform: Option<SelectionTransform>,
    pub delete_selection: bool,
    pub clear_selection: bool,
    pub select_all: bool,
    pub open_variations: bool,
    pub open_generator: bool,
    pub open_snapshots: bool,
    pub save_snapshot: bool,
    pub open_preview_window: bool,
    pub save_custom_palette: Option<String>,
    pub delete_custom_palette: Option<usize>,
    pub layer_select: Option<usize>,
    pub layer_visibility: Option<(usize, bool)>,
    pub layer_add: bool,
    pub layer_remove: bool,
    pub layer_move: Option<isize>,
    pub layer_merge_down: bool,
    pub load_underlay: bool,
    pub paste_underlay: bool,
    pub clear_underlay: bool,
    /// 自動グリッド化（max_colors, ignore_white_bg, use_palette）。
    pub trace_underlay: Option<(usize, bool, bool)>,
    pub clear_corner_overrides: bool,
    pub add_guide_preset: Option<GuidePreset>,
    pub remove_guide_index: Option<usize>,
    pub clear_guides: bool,
    pub toggle_guides_only: Option<bool>,
}

pub const PNG_SIZES: [u32; 4] = [512, 1024, 2048, 4096];

/// パネル描画に必要な状態参照。
/// これより高い密度では、スライダーのドラッグ中に絵を写し替えない（手を離したときに適用）。
const LIVE_DENSITY_LIMIT: u32 = 64;

pub struct PanelState<'a> {
    pub doc: &'a mut Document,
    /// 密度スライダーをドラッグ中で、まだ適用していない値。
    pub density_drag: &'a mut Option<u32>,
    /// 各レイヤーの現在のグリッドで塗られたセル数キャッシュ。
    pub layer_filled_counts: &'a [usize],
    pub active_color_rgb: &'a mut [u8; 3],
    pub palette_preset_idx: &'a mut usize,
    pub custom_palettes: &'a [CustomPalette],
    pub custom_palette_name: &'a mut String,
    pub tool: &'a mut PaintTool,
    pub guide_kind: &'a mut GuideToolKind,
    pub guide_snap: &'a mut bool,
    pub guide_symmetry: &'a mut bool,
    pub brush_size: u8,
    pub eraser_size: u8,
    pub show_grid_lines: &'a mut bool,
    pub show_fillet_preview: &'a mut bool,
    pub recent_colors: &'a [[u8; 3]],
    pub selection_len: usize,
    pub underlay: Option<&'a mut Underlay>,
    pub trace_max_colors: &'a mut usize,
    pub trace_ignore_white: &'a mut bool,
    pub trace_use_palette: &'a mut bool,
    pub carry_over_on_grid_switch: &'a mut bool,
    pub png_size: &'a mut u32,
    pub zoom: f32,
    pub used_colors: &'a [(String, usize)],
    pub can_undo: bool,
    pub can_redo: bool,
    pub snapshot_count: usize,
    pub finish_preview_tex: Option<egui::TextureId>,
    pub finish_mask_tex: Option<egui::TextureId>,
    pub cell_count: usize,
    pub filled_count: usize,
    pub status_message: Option<&'a str>,
}

/// 右側操作パネルを描画する。
/// セクション順: グリッド種別 -> 密度 -> 色 -> 対称 -> 背景 -> 表示 -> 編集 -> 書き出し
pub fn show_panel(ui: &mut egui::Ui, state: &mut PanelState<'_>) -> PanelActions {
    let mut actions = PanelActions::default();

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_max_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;

        // 1. グリッド種別
        section_heading(ui, i18n::SEC_GRID_TYPE);
        for (group_label, construction) in [("タイル", false), ("円・作図線", true)] {
            ui.small(group_label);
            ui.horizontal_wrapped(|ui| {
                for gt in GridType::ALL
                    .into_iter()
                    .filter(|gt| gt.is_construction() == construction)
                {
                    let selected = state.doc.grid.grid_type == gt;
                    let mut resp = ui.selectable_label(selected, i18n::grid_type_label(gt));
                    if gt.max_density() < GridParams::MAX_DENSITY {
                        resp = resp.on_hover_text(format!("密度は {} まで", gt.max_density()));
                    }
                    if resp.clicked() && !selected {
                        state.doc.grid.grid_type = gt;
                        // 種別ごとの密度の上限に合わせる
                        state.doc.grid.density = state.doc.grid.clamped_density();
                        actions.doc_changed = true;
                    }
                }
            });
        }
        ui.checkbox(state.carry_over_on_grid_switch, i18n::LABEL_CARRY_OVER);
        ui.separator();

        // 2. 密度
        section_heading(ui, i18n::SEC_DENSITY);
        let prev_density = state.doc.grid.density;
        let max_density = state.doc.grid.max_density();
        // 高密度ではグリッドの作り直しと絵の写し替えに時間がかかるため、
        // ドラッグ中は数値だけ動かし、手を離したときに 1 回だけ適用する
        let mut density_value = state.density_drag.unwrap_or(state.doc.grid.density);
        let density_resp = ui.add(
            egui::Slider::new(&mut density_value, GridParams::MIN_DENSITY..=max_density)
                .logarithmic(true)
                .step_by(1.0),
        );
        let heavy = density_value.max(state.doc.grid.density) > LIVE_DENSITY_LIMIT;
        if density_resp.dragged() && heavy {
            *state.density_drag = Some(density_value);
        } else {
            *state.density_drag = None;
            state.doc.grid.density = density_value;
        }
        actions.density_dragging = density_resp.dragged() && !heavy;
        if state.density_drag.is_some() {
            ui.small("離すと適用します");
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for d in [8_u32, 16, 24, 32, 48, 64, 96, 128, 192, 256]
                .into_iter()
                .filter(|&d| d <= max_density)
            {
                if ui
                    .selectable_label(state.doc.grid.density == d, format!("{d}"))
                    .on_hover_text(if d > LIVE_DENSITY_LIMIT {
                        "超高解像度（画像に近い表現・トレース向け。操作はやや重くなります）"
                    } else if d >= 32 {
                        "高解像度（AI作図・精密トレース向け）"
                    } else {
                        "標準解像度（ロゴ・アイコン向け）"
                    })
                    .clicked()
                    && state.doc.grid.density != d
                {
                    state.doc.grid.density = d;
                }
            }
        });
        if state.doc.grid.density != prev_density {
            actions.doc_changed = true;
        }
        ui.separator();

        // 3. 色・ツール
        section_heading(ui, i18n::SEC_COLOR);
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(*state.tool == PaintTool::Brush, i18n::TOOL_BRUSH)
                .clicked()
            {
                *state.tool = PaintTool::Brush;
            }
            if ui
                .selectable_label(*state.tool == PaintTool::Eraser, i18n::TOOL_ERASER)
                .clicked()
            {
                *state.tool = PaintTool::Eraser;
            }
            if ui
                .selectable_label(*state.tool == PaintTool::Bucket, i18n::TOOL_BUCKET)
                .clicked()
            {
                *state.tool = PaintTool::Bucket;
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (tool, label) in [
                (PaintTool::Line, i18n::TOOL_LINE),
                (PaintTool::Rect, i18n::TOOL_RECT),
                (PaintTool::Ellipse, i18n::TOOL_ELLIPSE),
                (PaintTool::Select, i18n::TOOL_SELECT),
                (PaintTool::Fillet, i18n::TOOL_FILLET),
                (PaintTool::Guide, i18n::TOOL_GUIDE),
            ] {
                if ui.selectable_label(*state.tool == tool, label).clicked() {
                    *state.tool = tool;
                }
            }
        });
        if *state.tool == PaintTool::Fillet {
            ui.small(i18n::HINT_FILLET);
        }
        if *state.tool == PaintTool::Guide || !state.doc.guides.is_empty() {
            ui.add_space(4.0);
            ui.strong("作図ガイド（交差領域を塗る）");
            if *state.tool == PaintTool::Guide {
                ui.small(i18n::HINT_GUIDE);
                ui.horizontal_wrapped(|ui| {
                    for (kind, label) in [
                        (GuideToolKind::Circle, "円"),
                        (GuideToolKind::Rect, "長方形"),
                        (GuideToolKind::InfiniteLine, "直線"),
                        (GuideToolKind::Segment, "線分"),
                        (GuideToolKind::Hexagon, "正6角形"),
                    ] {
                        ui.selectable_value(state.guide_kind, kind, label);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(state.guide_snap, "スナップ");
                    ui.checkbox(state.guide_symmetry, "対称配置");
                });
            }
            let mut guides_only = state.doc.guides_only;
            if ui
                .checkbox(&mut guides_only, "ガイドのみで分割（Logo Grid 風）")
                .on_hover_text("ON にするとベースグリッドを使わず、作図ガイドの交差だけで切り分けます")
                .changed()
            {
                actions.toggle_guides_only = Some(guides_only);
            }
            ui.horizontal_wrapped(|ui| {
                ui.small("プリセット:");
                for (preset, label) in [
                    (GuidePreset::GoldenCircles, "黄金比円"),
                    (GuidePreset::RuleOfThirds, "3分割線"),
                    (GuidePreset::CrossAndDiagonals, "十字+対角"),
                    (GuidePreset::VesicaPiscis, "2つの円"),
                ] {
                    if ui.small_button(label).clicked() {
                        actions.add_guide_preset = Some(preset);
                    }
                }
            });
            if !state.doc.guides.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.small(format!("配置済み: {} 件", state.doc.guides.len()));
                    if ui.small_button("すべて削除").clicked() {
                        actions.clear_guides = true;
                    }
                });
                let max_show = 8usize;
                for (i, g) in state.doc.guides.iter().enumerate().take(max_show) {
                    ui.horizontal(|ui| {
                        ui.small(format!("{}. {}", i + 1, g.label()));
                        if ui.small_button("×").clicked() {
                            actions.remove_guide_index = Some(i);
                        }
                    });
                }
                if state.doc.guides.len() > max_show {
                    ui.small(format!("…ほか {} 件", state.doc.guides.len() - max_show));
                }
            }
        }

        // ペン・消しゴムの太さ（それぞれ別に覚える）
        if matches!(*state.tool, PaintTool::Brush | PaintTool::Eraser) {
            let eraser = *state.tool == PaintTool::Eraser;
            let (label, current) = if eraser {
                (i18n::LABEL_ERASER_SIZE, state.eraser_size)
            } else {
                (i18n::LABEL_BRUSH_SIZE, state.brush_size)
            };
            let mut size = current;
            ui.horizontal(|ui| {
                ui.small(label);
                ui.add(egui::Slider::new(&mut size, MIN_BRUSH_SIZE..=MAX_BRUSH_SIZE))
                    .on_hover_text(i18n::HINT_TOOL_SIZE);
            });
            if size != current {
                actions.set_tool_size = Some((eraser, size));
            }
            if eraser {
                ui.small(i18n::HINT_ERASER_REGION);
            }
        }

        // 選択範囲の操作（選択ツール使用中または選択があるとき）
        if *state.tool == PaintTool::Select || state.selection_len > 0 {
            ui.small(format!("{}（{} セル）", i18n::LABEL_SELECTION, state.selection_len));
            ui.horizontal_wrapped(|ui| {
                let enabled = state.selection_len > 0;
                for (label, tf) in [
                    (i18n::BTN_FLIP_H, SelectionTransform::FlipHorizontal),
                    (i18n::BTN_FLIP_V, SelectionTransform::FlipVertical),
                    (i18n::BTN_ROTATE_CW, SelectionTransform::RotateCw),
                    (i18n::BTN_ROTATE_CCW, SelectionTransform::RotateCcw),
                ] {
                    if ui.add_enabled(enabled, egui::Button::new(label).small()).clicked() {
                        actions.selection_transform = Some(tf);
                    }
                }
                if ui
                    .add_enabled(enabled, egui::Button::new(i18n::BTN_DELETE_SELECTION).small())
                    .clicked()
                {
                    actions.delete_selection = true;
                }
                if ui.small_button(i18n::BTN_SELECT_ALL).clicked() {
                    actions.select_all = true;
                }
                if ui
                    .add_enabled(enabled, egui::Button::new(i18n::BTN_CLEAR_SELECTION).small())
                    .clicked()
                {
                    actions.clear_selection = true;
                }
            });
            ui.small(i18n::HINT_SELECTION);
        }

        // パレットプリセット＋カスタムパレット切替
        let total_palettes = PALETTE_PRESETS.len() + state.custom_palettes.len();
        let palette_idx = (*state.palette_preset_idx).min(total_palettes.saturating_sub(1));
        *state.palette_preset_idx = palette_idx;
        let selected_palette_name = if palette_idx < PALETTE_PRESETS.len() {
            PALETTE_PRESETS[palette_idx].name
        } else {
            state.custom_palettes[palette_idx - PALETTE_PRESETS.len()]
                .name
                .as_str()
        };
        ui.horizontal(|ui| {
            ui.small(i18n::LABEL_PALETTE_PRESET);
            egui::ComboBox::from_id_salt("palette_preset_combo")
                .selected_text(selected_palette_name)
                .width(120.0)
                .show_ui(ui, |ui| {
                    for (idx, preset) in PALETTE_PRESETS.iter().enumerate() {
                        ui.selectable_value(state.palette_preset_idx, idx, preset.name);
                    }
                    if !state.custom_palettes.is_empty() {
                        ui.separator();
                        for (ci, cp) in state.custom_palettes.iter().enumerate() {
                            ui.selectable_value(
                                state.palette_preset_idx,
                                PALETTE_PRESETS.len() + ci,
                                format!("★ {}", cp.name),
                            );
                        }
                    }
                });
            if palette_idx >= PALETTE_PRESETS.len()
                && ui
                    .small_button("削除")
                    .on_hover_text("選択中のカスタムパレットを削除します")
                    .clicked()
            {
                actions.delete_custom_palette = Some(palette_idx - PALETTE_PRESETS.len());
            }
        });

        let current_palette: Vec<String> = if palette_idx < PALETTE_PRESETS.len() {
            PALETTE_PRESETS[palette_idx]
                .colors
                .iter()
                .map(|s| (*s).to_string())
                .collect()
        } else {
            state.custom_palettes[palette_idx - PALETTE_PRESETS.len()]
                .colors
                .clone()
        };
        let active_hex = format_hex_color(*state.active_color_rgb);
        egui::Grid::new("palette_grid")
            .spacing(Vec2::splat(6.0))
            .show(ui, |ui| {
                for (i, hex) in current_palette.iter().enumerate() {
                    let Some([r, g, b, _]) = parse_hex_color(hex) else {
                        continue;
                    };
                    let color = Color32::from_rgb(r, g, b);
                    let is_selected =
                        *state.tool != PaintTool::Eraser && active_hex.eq_ignore_ascii_case(hex);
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
                    let tip = if i < 10 {
                        format!("{hex} (キー: {key_label})")
                    } else {
                        hex.clone()
                    };
                    let resp = resp.on_hover_text(tip);

                    if resp.clicked() {
                        *state.active_color_rgb = [r, g, b];
                        if *state.tool == PaintTool::Eraser {
                            *state.tool = PaintTool::Brush;
                        }
                    }
                    if (i + 1) % 5 == 0 {
                        ui.end_row();
                    }
                }
            });

        // カスタムパレット保存
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(state.custom_palette_name)
                    .hint_text("パレット名")
                    .desired_width(115.0),
            );
            if ui
                .small_button("使用色を保存")
                .on_hover_text("現在の図の使用色（なければ最近の色）をカスタムパレットとして保存します")
                .clicked()
            {
                actions.save_custom_palette = Some(state.custom_palette_name.clone());
            }
        });

        ui.horizontal(|ui| {
            ui.label(i18n::LABEL_CUSTOM_COLOR);
            if ui.color_edit_button_srgb(state.active_color_rgb).changed()
                && *state.tool == PaintTool::Eraser
            {
                *state.tool = PaintTool::Brush;
            }
            ui.monospace(format_hex_color(*state.active_color_rgb));
        });

        // 調和する色の提案と最近使った色
        let active = *state.active_color_rgb;
        let harmony: Vec<([u8; 3], String)> = harmony_suggestions(active)
            .into_iter()
            .map(|(label, rgb)| (rgb, format!("{label} {}", format_hex_color(rgb))))
            .collect();
        ui.small(i18n::LABEL_HARMONY);
        let mut picked = swatch_row(ui, &harmony, active);
        if !state.recent_colors.is_empty() {
            let recent: Vec<([u8; 3], String)> = state
                .recent_colors
                .iter()
                .map(|&rgb| (rgb, format_hex_color(rgb)))
                .collect();
            ui.small(i18n::LABEL_RECENT_COLORS);
            picked = swatch_row(ui, &recent, active).or(picked);
        }
        if let Some(rgb) = picked {
            *state.active_color_rgb = rgb;
            if matches!(*state.tool, PaintTool::Eraser | PaintTool::Select) {
                *state.tool = PaintTool::Brush;
            }
        }

        // 使用中の色一覧（クリックで選択・カラーピッカーで一括置換）
        if !state.used_colors.is_empty() {
            ui.add_space(2.0);
            ui.small(i18n::LABEL_USED_COLORS);
            for (hex, count) in state.used_colors {
                let Some([r, g, b, _]) = parse_hex_color(hex) else {
                    continue;
                };
                ui.horizontal(|ui| {
                    let mut rgb = [r, g, b];
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        let new_hex = format_hex_color(rgb);
                        actions.replace_color = Some((hex.clone(), new_hex));
                    }
                    if ui
                        .selectable_label(
                            active_hex.eq_ignore_ascii_case(hex),
                            format!("{hex} ({count})"),
                        )
                        .clicked()
                    {
                        *state.active_color_rgb = [r, g, b];
                        if *state.tool == PaintTool::Eraser {
                            *state.tool = PaintTool::Brush;
                        }
                    }
                });
            }
        }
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
        ui.checkbox(state.show_fillet_preview, i18n::LABEL_SHOW_FILLET_PREVIEW)
            .on_hover_text("角丸・面取り・セルの隙間をメインキャンバス上でもリアルタイム確認します（角丸ツール時は自動 ON）");
        ui.horizontal(|ui| {
            ui.label(format!("ズーム: {:.0}%", state.zoom * 100.0));
            if ui.small_button(i18n::BTN_RESET_VIEW).clicked() {
                actions.reset_view = true;
            }
        });
        ui.separator();

        // 6b. レイヤー（上が手前）
        section_heading(ui, i18n::SEC_LAYERS);
        let count = state.doc.layer_count();
        let active = state.doc.active_layer.min(count.saturating_sub(1));
        for i in (0..count).rev() {
            let (name, visible) = match state.doc.layers.get(i) {
                Some(l) => (l.name.clone(), l.visible),
                None => ("レイヤー 1".to_string(), true),
            };
            let cells_in_grid = state.layer_filled_counts.get(i).copied().unwrap_or(0);
            ui.horizontal(|ui| {
                let mut vis = visible;
                if ui
                    .checkbox(&mut vis, "")
                    .on_hover_text(i18n::HINT_LAYER_VISIBLE)
                    .changed()
                {
                    actions.layer_visibility = Some((i, vis));
                }
                let label = format!("{name}（{cells_in_grid}）");
                if ui.selectable_label(i == active, label).clicked() && i != active {
                    actions.layer_select = Some(i);
                }
            });
        }
        if !state.doc.active_layer_visible() {
            ui.colored_label(Color32::from_rgb(251, 191, 36), i18n::WARN_LAYER_HIDDEN);
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(count < MAX_LAYERS, egui::Button::new(i18n::BTN_LAYER_ADD).small())
                .clicked()
            {
                actions.layer_add = true;
            }
            if ui
                .add_enabled(count > 1, egui::Button::new(i18n::BTN_LAYER_REMOVE).small())
                .clicked()
            {
                actions.layer_remove = true;
            }
            if ui
                .add_enabled(active + 1 < count, egui::Button::new(i18n::BTN_LAYER_UP).small())
                .clicked()
            {
                actions.layer_move = Some(1);
            }
            if ui
                .add_enabled(active > 0, egui::Button::new(i18n::BTN_LAYER_DOWN).small())
                .clicked()
            {
                actions.layer_move = Some(-1);
            }
            if ui
                .add_enabled(active > 0, egui::Button::new(i18n::BTN_LAYER_MERGE).small())
                .clicked()
            {
                actions.layer_merge_down = true;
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
        ui.horizontal_wrapped(|ui| {
            if ui.button(i18n::BTN_VARIATIONS).clicked() {
                actions.open_variations = true;
            }
            if ui.button(i18n::BTN_GENERATOR).clicked() {
                actions.open_generator = true;
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.small_button(i18n::BTN_SNAPSHOT_SAVE).clicked() {
                actions.save_snapshot = true;
            }
            let snap_label = if state.snapshot_count > 0 {
                format!("{} ({})", i18n::BTN_SNAPSHOTS, state.snapshot_count)
            } else {
                i18n::BTN_SNAPSHOTS.to_string()
            };
            if ui.small_button(snap_label).clicked() {
                actions.open_snapshots = true;
            }
        });
        ui.separator();

        // 7b. 下絵
        section_heading(ui, i18n::SEC_UNDERLAY);
        match state.underlay.as_deref_mut() {
            Some(u) => {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut u.visible, "");
                    ui.label(egui::RichText::new(&u.name).small())
                        .on_hover_text(i18n::HINT_UNDERLAY);
                });
                let mut pct = (u.opacity * 100.0).round() as u32;
                if ui
                    .add(
                        egui::Slider::new(&mut pct, 5..=100)
                            .suffix("%")
                            .text(i18n::LABEL_UNDERLAY_OPACITY),
                    )
                    .changed()
                {
                    u.opacity = pct as f32 / 100.0;
                }
                let mut scale_pct = (u.scale * 100.0).round() as u32;
                if ui
                    .add(
                        egui::Slider::new(&mut scale_pct, 25..=300)
                            .suffix("%")
                            .text("拡大率"),
                    )
                    .changed()
                {
                    u.scale = scale_pct as f32 / 100.0;
                }
                let mut ox_pct = (u.offset_x * 100.0).round() as i32;
                if ui
                    .add(egui::Slider::new(&mut ox_pct, -50..=50).suffix("%").text("位置 X"))
                    .changed()
                {
                    u.offset_x = ox_pct as f32 / 100.0;
                }
                let mut oy_pct = (u.offset_y * 100.0).round() as i32;
                if ui
                    .add(egui::Slider::new(&mut oy_pct, -50..=50).suffix("%").text("位置 Y"))
                    .changed()
                {
                    u.offset_y = oy_pct as f32 / 100.0;
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button(i18n::BTN_LOAD_UNDERLAY).clicked() {
                        actions.load_underlay = true;
                    }
                    if ui
                        .small_button("クリップボードから貼付")
                        .on_hover_text("コピーした画像（スクショ・画像生成AIなど）を下絵として貼り付けます (Ctrl+Shift+V)")
                        .clicked()
                    {
                        actions.paste_underlay = true;
                    }
                    if ((u.scale - 1.0).abs() > 0.001
                        || u.offset_x.abs() > 0.001
                        || u.offset_y.abs() > 0.001)
                        && ui.small_button("位置リセット").clicked()
                    {
                        u.scale = 1.0;
                        u.offset_x = 0.0;
                        u.offset_y = 0.0;
                    }
                    if ui.small_button(i18n::BTN_CLEAR_UNDERLAY).clicked() {
                        actions.clear_underlay = true;
                    }
                });
                // 自動グリッド化（ワンクリック・トレース）
                ui.add_space(4.0);
                ui.small("自動グリッド化（トレース）");
                ui.horizontal_wrapped(|ui| {
                    ui.small("色数:");
                    for (label, n) in [
                        ("そのまま", 0usize),
                        ("2", 2),
                        ("4", 4),
                        ("6", 6),
                        ("8", 8),
                        ("16", 16),
                    ] {
                        ui.selectable_value(state.trace_max_colors, n, label);
                    }
                });
                ui.checkbox(state.trace_ignore_white, "白背景を除外");
                ui.checkbox(state.trace_use_palette, "選択中パレットの色に合わせる");
                if ui
                    .button(i18n::BTN_TRACE_UNDERLAY)
                    .on_hover_text("下絵の色を現在のグリッドへ自動で落とし込みます（元に戻す可）")
                    .clicked()
                {
                    actions.trace_underlay = Some((
                        *state.trace_max_colors,
                        *state.trace_ignore_white,
                        *state.trace_use_palette,
                    ));
                }
            }
            None => {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(i18n::BTN_LOAD_UNDERLAY)
                        .on_hover_text(i18n::HINT_UNDERLAY)
                        .clicked()
                    {
                        actions.load_underlay = true;
                    }
                    if ui
                        .button("クリップボードから貼付")
                        .on_hover_text("コピーした画像（スクショ・画像生成AIなど）を下絵として貼り付けます (Ctrl+Shift+V)")
                        .clicked()
                    {
                        actions.paste_underlay = true;
                    }
                });
            }
        }
        ui.separator();

        // 8. 書き出し
        section_heading(ui, i18n::SEC_EXPORT);
        ui.checkbox(&mut state.doc.export.merge_same_color, i18n::LABEL_MERGE_SVG);
        if state.doc.layer_count() > 1 {
            ui.checkbox(
                &mut state.doc.export.layer_groups,
                "SVG をレイヤーごとに分ける",
            )
            .on_hover_text("表示中のレイヤーごとに <g id=\"layer-N\"> でグループ分けして出力します");
        }
        ui.checkbox(&mut state.doc.export.trim, i18n::LABEL_TRIM);
        ui.add_enabled_ui(state.doc.export.trim, |ui| {
            let mut pct = (state.doc.export.padding * 100.0).round() as u32;
            if ui
                .add(
                    egui::Slider::new(&mut pct, 0..=(MAX_PADDING * 100.0) as u32)
                        .suffix("%")
                        .text(i18n::LABEL_PADDING),
                )
                .changed()
            {
                state.doc.export.padding = pct as f64 / 100.0;
            }
        });
        let mut corner_pct = (state.doc.export.corner * 100.0).round() as u32;
        if ui
            .add(
                egui::Slider::new(&mut corner_pct, 0..=(MAX_CORNER * 100.0) as u32)
                    .suffix("%")
                    .text(i18n::LABEL_CORNER),
            )
            .on_hover_text("結合された図形の角を丸める／面取りする大きさ（100% = 1マス分、最大 400%）")
            .changed()
        {
            state.doc.export.corner = corner_pct as f64 / 100.0;
        }
        if state.doc.export.corner > 0.0 || !state.doc.corner_overrides.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.small("形状:");
                ui.selectable_value(
                    &mut state.doc.export.corner_style,
                    CornerStyle::Round,
                    "角丸 (R)",
                );
                ui.selectable_value(
                    &mut state.doc.export.corner_style,
                    CornerStyle::Chamfer,
                    "面取り (C)",
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.small("対象:");
                ui.selectable_value(
                    &mut state.doc.export.corner_target,
                    CornerTarget::Both,
                    "すべて",
                );
                ui.selectable_value(
                    &mut state.doc.export.corner_target,
                    CornerTarget::Outer,
                    "外角のみ",
                );
                ui.selectable_value(
                    &mut state.doc.export.corner_target,
                    CornerTarget::Inner,
                    "内角のみ",
                );
            });
        }
        if !state.doc.corner_overrides.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.small(format!("個別指定: {} 箇所", state.doc.corner_overrides.len()));
                if ui.small_button("すべてリセット").clicked() {
                    actions.clear_corner_overrides = true;
                }
            });
        }
        let mut gap_pct = (state.doc.export.gap * 100.0).round() as u32;
        if ui
            .add(
                egui::Slider::new(&mut gap_pct, 0..=(MAX_GAP * 100.0) as u32)
                    .suffix("%")
                    .text(i18n::LABEL_GAP),
            )
            .changed()
        {
            state.doc.export.gap = gap_pct as f64 / 100.0;
        }
        // 外殻スムージング（ドット絵の階段を滑らかな斜め線・曲線へ非破壊変換）
        ui.add_space(4.0);
        ui.add_enabled_ui(state.doc.export.merge_same_color, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.small("外殻:");
                ui.selectable_value(
                    &mut state.doc.export.smooth_mode,
                    SmoothMode::Off,
                    "オフ",
                );
                ui.selectable_value(
                    &mut state.doc.export.smooth_mode,
                    SmoothMode::Diagonal,
                    "斜めつなぎ",
                )
                .on_hover_text("1〜2マスの階段を斜め線で滑らかに繋ぎ、長い直線・直角はシャープに保ちます");
                ui.selectable_value(
                    &mut state.doc.export.smooth_mode,
                    SmoothMode::Curve,
                    "曲線",
                )
                .on_hover_text("輪郭を滑らかな曲線（Chaikin スムージング）で有機的に繋ぎます");
            });
            if state.doc.export.smooth_mode != SmoothMode::Off {
                ui.horizontal_wrapped(|ui| {
                    ui.small("範囲:");
                    ui.selectable_value(
                        &mut state.doc.export.smooth_scope,
                        SmoothScope::Outer,
                        "外殻のみ",
                    )
                    .on_hover_text("背景と接する外周だけ滑らかにし、多色の色境目に隙間を作りません");
                    ui.selectable_value(
                        &mut state.doc.export.smooth_scope,
                        SmoothScope::All,
                        "全体",
                    )
                    .on_hover_text("色同士の境界も同期して滑らかにします（3色交差点は固定）");
                });
                let mut sm_pct = (state.doc.export.smooth_strength * 100.0).round() as u32;
                if ui
                    .add(
                        egui::Slider::new(&mut sm_pct, 10..=100)
                            .suffix("%")
                            .text("滑らかさ"),
                    )
                    .changed()
                {
                    state.doc.export.smooth_strength = sm_pct as f64 / 100.0;
                }
            }
        });
        if !state.doc.export.merge_same_color {
            ui.small("※「同色セルを結合」がオンのとき有効");
        }
        ui.horizontal_wrapped(|ui| {
            ui.small(i18n::LABEL_PNG_SIZE);
            for &sz in &PNG_SIZES {
                if ui
                    .selectable_label(*state.png_size == sz, format!("{sz}px"))
                    .clicked()
                {
                    *state.png_size = sz;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(i18n::BTN_EXPORT_SVG).clicked() {
                actions.export_svg = true;
            }
            if ui.button(i18n::BTN_COPY_SVG).clicked() {
                actions.copy_svg = true;
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(i18n::BTN_EXPORT_PNG).clicked() {
                actions.export_png = true;
            }
            if ui
                .button(i18n::BTN_COPY_PNG)
                .on_hover_text("上で選んだ大きさの PNG 画像をクリップボードへコピーします")
                .clicked()
            {
                actions.copy_png = true;
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(i18n::BTN_COPY_JSON)
                .on_hover_text("保存ファイルと同じ内容（JSON）をクリップボードへコピーします")
                .clicked()
            {
                actions.copy_json = true;
            }
            if ui.button(i18n::BTN_EXPORT_FAVICON).clicked() {
                actions.export_favicon = true;
            }
            if ui
                .button(i18n::BTN_EXPORT_KIT)
                .on_hover_text("カラー・白地・単色の黒・単色の白・黒地に白を、SVG と PNG でまとめて書き出します")
                .clicked()
            {
                actions.export_kit = true;
            }
        });
        ui.separator();

        // 9. リアルタイム小サイズ・モノクロ・仕上がりプレビュー（クリックで拡大ウィンドウを開く）
        section_heading(ui, i18n::SEC_PREVIEW);
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                if draw_textured_preview(
                    ui,
                    52.0,
                    state.finish_preview_tex,
                    Color32::from_rgb(38, 42, 50),
                    4.0,
                ) {
                    actions.open_preview_window = true;
                }
                ui.small("仕上がり");
            });
            ui.add_space(4.0);
            ui.vertical(|ui| {
                if draw_textured_preview_tinted(
                    ui,
                    52.0,
                    state.finish_mask_tex,
                    Color32::WHITE,
                    Color32::from_rgb(15, 23, 42),
                    4.0,
                ) {
                    actions.open_preview_window = true;
                }
                ui.small("単色(白)");
            });
            ui.add_space(4.0);
            ui.vertical(|ui| {
                if draw_textured_preview_tinted(
                    ui,
                    52.0,
                    state.finish_mask_tex,
                    Color32::from_rgb(15, 23, 42),
                    Color32::WHITE,
                    4.0,
                ) {
                    actions.open_preview_window = true;
                }
                ui.small("単色(黒)");
            });
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(12.0);
                if draw_textured_preview(
                    ui,
                    28.0,
                    state.finish_preview_tex,
                    Color32::from_rgb(38, 42, 50),
                    6.0,
                ) {
                    actions.open_preview_window = true;
                }
                ui.small("極小");
            });
        });
        if ui.small_button(i18n::BTN_PREVIEW_WINDOW).clicked() {
            actions.open_preview_window = true;
        }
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

pub fn draw_mini_preview(
    ui: &mut egui::Ui,
    size: f32,
    doc: &Document,
    cells: &[Cell],
    meshes: &[CellRenderMesh],
    bg_color: Color32,
    override_color: Option<Color32>,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, bg_color);

    let scale = size / CANVAS_SIZE as f32;
    let fills = doc.visible_fills();
    let mut mesh = Mesh::default();
    for (cell, cell_mesh) in cells.iter().zip(meshes.iter()) {
        let Some(hex) = fills.get(&cell.id) else {
            continue;
        };
        let color = if let Some(ov) = override_color {
            ov
        } else if let Some([r, g, b, a]) = parse_hex_color(hex) {
            Color32::from_rgba_unmultiplied(r, g, b, a)
        } else {
            continue;
        };
        if cell_mesh.indices.is_empty() {
            continue;
        }
        let base = mesh.vertices.len() as u32;
        for &v in &cell_mesh.vertices {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: Pos2::new(rect.min.x + v[0] * scale, rect.min.y + v[1] * scale),
                uv: egui::epaint::WHITE_UV,
                color,
            });
        }
        for &i in &cell_mesh.indices {
            mesh.indices.push(base + i);
        }
    }
    if !mesh.is_empty() {
        painter.add(Shape::mesh(mesh));
    }

    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, Color32::from_gray(75)),
        egui::StrokeKind::Inside,
    );
}
