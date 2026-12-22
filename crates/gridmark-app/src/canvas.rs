//! キャンバス描画（メッシュ一括投入）とポインタ操作（ズーム・パン・スポイト・補間塗り）。

use eframe::egui::{
    self, Color32, CursorIcon, Mesh, PointerButton, Pos2, Rect, Sense, Shape, Stroke, Vec2,
};
use gridmark_core::arrangement::{
    GuideShape, snap_guide_point, symmetry_guide_shapes,
};
use gridmark_core::brush::{brush_cells, brush_radius, connected_region};

use crate::render_cache::FillRenderCache;
use gridmark_core::document::{Background, Document, Fills, Symmetry, flood_fill, symmetry_points};
use gridmark_core::export_common::{
    CornerStyle, FilletCorner, MAX_CORNER, PathCmd, build_vertex_color_counts, cell_shape,
    collect_fillet_corners, contour_path_styled, merged_shapes_for_export,
};
use gridmark_core::geometry::{CellRenderMesh, Point, SpatialIndex, parse_hex_color};
use gridmark_core::grids::Cell;
use gridmark_core::geometry::polygon_centroid;
use gridmark_core::selection::{SelectionTransform, select_in_rect, transform_selection};
use gridmark_core::shapes::{ShapeKind, shape_cell_indices};
use gridmark_core::{CANVAS_CENTER, CANVAS_SIZE};

/// 描画ツール種別。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintTool {
    Brush,
    Eraser,
    Bucket,
    Line,
    Rect,
    Ellipse,
    /// 範囲選択（ドラッグで選択、選択内からドラッグで移動、Ctrl+ドラッグで複製）。
    Select,
    /// 個別の角を丸める／面取りするフィレットツール（ドラッグで半径調整）。
    Fillet,
    /// 任意の円・長方形・直線・正多角形を配置して交差領域を切り分ける作図ガイドツール。
    Guide,
}

/// 作図ガイドツールで配置する図形の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideToolKind {
    Circle,
    Rect,
    InfiniteLine,
    Segment,
    Hexagon,
}

/// 作図ガイドのドラッグ状態。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GuideDrag {
    pub start: Point,
    pub current: Point,
    pub snapped_start: bool,
    pub snapped_current: bool,
}

fn build_guide_shape(kind: GuideToolKind, start: Point, end: Point) -> Option<GuideShape> {
    let dist = (end[0] - start[0]).hypot(end[1] - start[1]);
    if dist < 4.0 {
        return None;
    }
    Some(match kind {
        GuideToolKind::Circle => GuideShape::Circle {
            cx: start[0],
            cy: start[1],
            r: dist,
        },
        GuideToolKind::Rect => {
            if (end[0] - start[0]).abs() < 4.0 || (end[1] - start[1]).abs() < 4.0 {
                return None;
            }
            GuideShape::Rect {
                x0: start[0],
                y0: start[1],
                x1: end[0],
                y1: end[1],
            }
        }
        GuideToolKind::InfiniteLine => GuideShape::Line {
            x0: start[0],
            y0: start[1],
            x1: end[0],
            y1: end[1],
            infinite: true,
        },
        GuideToolKind::Segment => GuideShape::Line {
            x0: start[0],
            y0: start[1],
            x1: end[0],
            y1: end[1],
            infinite: false,
        },
        GuideToolKind::Hexagon => GuideShape::Polygon {
            cx: start[0],
            cy: start[1],
            r: dist,
            sides: 6,
            angle_deg: 0.0,
        },
    })
}

/// フィレットツールのドラッグ状態。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilletDrag {
    pub corner: Point,
    pub initial_radius: f64,
    pub style: Option<CornerStyle>,
    pub dragged: bool,
}

/// 選択ツールのドラッグ状態。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SelectDrag {
    /// 矩形で範囲を選択中。
    Selecting { start: Point },
    /// 選択範囲を移動中（duplicate なら複製）。
    Moving { start: Point, duplicate: bool },
}

/// 下絵の描画情報。
#[derive(Debug, Clone, Copy)]
pub struct UnderlayView {
    pub texture: egui::TextureId,
    pub aspect: f32,
    pub opacity: f32,
    pub scale: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

const SELECTION_ACCENT: Color32 = Color32::from_rgb(56, 189, 248);

/// 始点セルの重心から終点セルの重心へのベクトル（格子に沿った移動量）を返す。
fn snapped_offset(cells: &[Cell], spatial: &SpatialIndex, start: Point, end: Point) -> Option<(f64, f64)> {
    let a = spatial.hit_test(start, cells)?;
    let b = spatial.hit_test(end, cells)?;
    let ca = polygon_centroid(&cells[a].points);
    let cb = polygon_centroid(&cells[b].points);
    Some((cb[0] - ca[0], cb[1] - ca[1]))
}

impl PaintTool {
    /// 図形ツールなら対応する図形種別を返す。
    pub fn shape_kind(self) -> Option<ShapeKind> {
        match self {
            PaintTool::Line => Some(ShapeKind::Line),
            PaintTool::Rect => Some(ShapeKind::Rect),
            PaintTool::Ellipse => Some(ShapeKind::Ellipse),
            _ => None,
        }
    }
}

/// キャンバスのズーム・パン状態。
#[derive(Debug, Clone, Copy)]
pub struct CanvasView {
    pub zoom: f32,
    pub pan: Vec2,
}

impl Default for CanvasView {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
        }
    }
}

impl CanvasView {
    pub const MIN_ZOOM: f32 = 0.5;
    pub const MAX_ZOOM: f32 = 16.0;

    pub fn reset(&mut self) {
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
    }

    pub fn zoom_by(&mut self, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
    }
}

/// キャンバス操作の結果（アプリ側へ通知するイベント）。
#[derive(Debug, Default)]
pub struct CanvasInteraction {
    pub stroke_started: bool,
    pub modified: bool,
    pub stroke_ended: bool,
    pub picked_color: Option<[u8; 3]>,
    pub fillet_ended: bool,
    pub fillet_status: Option<String>,
    pub added_guides: Vec<GuideShape>,
    pub remove_guide_index: Option<usize>,
}

/// キャンバス描画に必要なコンテキスト。
pub struct CanvasState<'a> {
    pub doc: &'a mut Document,
    pub cells: &'a [Cell],
    pub meshes: &'a [CellRenderMesh],
    pub spatial: &'a SpatialIndex,
    pub adjacency: &'a [Vec<usize>],
    /// 代表的なセルの一辺（ブラシ半径の基準）。
    pub cell_size: f64,
    /// ペンの太さ（1 = 1 マス）。
    pub brush_size: u8,
    /// 消しゴムの太さ。右クリック・Alt+左での消去にも使う。
    pub eraser_size: u8,
    pub view: &'a mut CanvasView,
    pub active_color_hex: &'a str,
    pub tool: PaintTool,
    pub show_grid_lines: bool,
    pub stroke_snapshot: &'a mut Option<Fills>,
    pub stroke_changed: &'a mut bool,
    pub last_paint_pos: &'a mut Option<Point>,
    /// 図形ツールのドラッグ始点と、消去モードかどうか。
    pub shape_start: &'a mut Option<(Point, bool)>,
    pub selection: &'a mut Vec<usize>,
    pub select_drag: &'a mut Option<SelectDrag>,
    pub fillet_drag: &'a mut Option<FilletDrag>,
    pub fillet_doc_snapshot: &'a mut Option<Document>,
    pub guide_kind: GuideToolKind,
    pub guide_snap: bool,
    pub guide_symmetry: bool,
    pub guide_drag: &'a mut Option<GuideDrag>,
    /// キャンバス全面の仕上がり（角丸・隙間反映）テクスチャ。Some のときは生メッシュの代わりに描画する。
    pub canvas_finish_tex: Option<egui::TextureId>,
    pub underlay: Option<UnderlayView>,
    /// 塗りの描画キャッシュと、文書のリビジョン（変更回数）。
    pub fill_cache: &'a mut FillRenderCache,
    pub render_rev: u64,
}

/// キャンバスを描画し、ズーム・パン・スポイト・クリック／ドラッグ補間塗りを処理する。
pub fn show_canvas(ui: &mut egui::Ui, state: &mut CanvasState<'_>) -> CanvasInteraction {
    let mut result = CanvasInteraction::default();

    let avail = ui.available_size();
    let base_side = avail.x.min(avail.y).max(120.0);

    let (outer_rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());

    let compute_canvas_rect = |view: &CanvasView| -> Rect {
        let side = base_side * view.zoom;
        let center = outer_rect.center() + view.pan;
        Rect::from_center_size(center, Vec2::splat(side))
    };

    // 1. ホイールズーム（案1: ホイール単体 / Ctrl+ホイール / ピンチ 共通でカーソル位置中心にズーム）
    if response.hovered() {
        let (scroll_y, pinch_zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let factor = if (pinch_zoom - 1.0).abs() > 1e-4 {
            pinch_zoom
        } else if scroll_y.abs() > 0.0 {
            (1.0_f32 + scroll_y * 0.0022).clamp(0.75, 1.35)
        } else {
            1.0
        };

        if (factor - 1.0).abs() > 1e-4 {
            let old_rect = compute_canvas_rect(state.view);
            let old_zoom = state.view.zoom;
            let new_zoom = (old_zoom * factor).clamp(CanvasView::MIN_ZOOM, CanvasView::MAX_ZOOM);

            if (new_zoom - old_zoom).abs() > f32::EPSILON {
                let anchor = ui
                    .input(|i| i.pointer.hover_pos())
                    .unwrap_or_else(|| outer_rect.center());
                // カーソル下のキャンバス正規化位置を維持するように pan を補正
                let rel = (anchor - old_rect.center()) / old_zoom;
                state.view.zoom = new_zoom;
                let new_center = anchor - rel * new_zoom;
                state.view.pan = new_center - outer_rect.center();
            }
        }
    }

    // 中ボタンダブルクリックでビューリセット
    if response.double_clicked_by(PointerButton::Middle) {
        state.view.reset();
    }

    // 2. パン操作（中ボタンドラッグ または Space + 左ドラッグ）
    let space_held = ui.input(|i| i.key_down(egui::Key::Space));
    let middle_down = ui.input(|i| i.pointer.button_down(PointerButton::Middle));
    // 押して離すまでが 1 フレームに収まった素早いクリックも取りこぼさないよう、
    // このフレーム中に押されたボタンも「押している」とみなす（離した判定は次のフレームで行う）
    let (primary_down, secondary_down, quick_click) = ui.input(|i| {
        let primary_pressed = i.pointer.button_pressed(PointerButton::Primary);
        let secondary_pressed = i.pointer.button_pressed(PointerButton::Secondary);
        let quick = (primary_pressed && !i.pointer.primary_down())
            || (secondary_pressed && !i.pointer.secondary_down());
        (
            i.pointer.primary_down() || primary_pressed,
            i.pointer.secondary_down() || secondary_pressed,
            quick,
        )
    });
    if quick_click {
        // 離した判定（ストロークの終了）を行うため、次のフレームを必ず描く
        ui.ctx().request_repaint();
    }

    let is_panning =
        (response.hovered() || response.dragged()) && (middle_down || (space_held && primary_down));

    if is_panning {
        let delta = ui.input(|i| i.pointer.delta());
        state.view.pan += delta;
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if response.hovered() && space_held {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }

    let canvas_rect = compute_canvas_rect(state.view);
    let scale = canvas_rect.width() / CANVAS_SIZE as f32;

    let to_screen = |pt: [f32; 2]| -> Pos2 {
        Pos2::new(
            canvas_rect.min.x + pt[0] * scale,
            canvas_rect.min.y + pt[1] * scale,
        )
    };
    let to_canvas = |pos: Pos2| -> Point {
        [
            ((pos.x - canvas_rect.min.x) / scale) as f64,
            ((pos.y - canvas_rect.min.y) / scale) as f64,
        ]
    };

    // 3. スポイト操作（Shift + 左クリック または I キー押下中 + 左クリック）
    let shift_held = ui.input(|i| i.modifiers.shift);
    let eyedropper_held = shift_held || ui.input(|i| i.key_down(egui::Key::I));
    let alt_held = ui.input(|i| i.modifiers.alt);
    let command_held = ui.input(|i| i.modifiers.command);
    // 消しゴム＋Ctrl：クリックで同じ色のつながりをまとめて消す
    // （ドラッグで消している途中に Ctrl を押した場合は、そのストロークを先に終える）
    let eraser_region_mode =
        state.tool == PaintTool::Eraser && command_held && state.stroke_snapshot.is_none();
    let pointer_pos = ui.input(|i| i.pointer.interact_pos());

    if response.hovered() && eyedropper_held && !is_panning {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }

    let is_eyedropper_click = !is_panning
        && (response.hovered() || response.dragged())
        && primary_down
        && eyedropper_held;

    // フィレットツール用の角リスト（フィレットツール選択中かつセル数が現実的な範囲のみ収集）
    let fillet_corners: Vec<FilletCorner> =
        if state.tool == PaintTool::Fillet && state.cells.len() <= 20_000 {
            collect_fillet_corners(state.doc, state.cells, &state.doc.export)
        } else {
            Vec::new()
        };

    let find_nearest_corner = |screen_pos: Pos2| -> Option<FilletCorner> {
        let hit_px = 18.0f32;
        let hit_sq = hit_px * hit_px;
        fillet_corners
            .iter()
            .filter_map(|&c| {
                let sp = to_screen([c.point[0] as f32, c.point[1] as f32]);
                let d2 = (sp.x - screen_pos.x).powi(2) + (sp.y - screen_pos.y).powi(2);
                (d2 <= hit_sq).then_some((c, d2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(c, _)| c)
    };

    if is_eyedropper_click {
        if let Some(pos) = pointer_pos {
            let pt = to_canvas(pos);
            if let Some(idx) = state.spatial.hit_test(pt, state.cells)
                && let Some(hex) = state.doc.visible_fills().get(&state.cells[idx].id)
                && let Some([r, g, b, _]) = parse_hex_color(hex)
            {
                result.picked_color = Some([r, g, b]);
            }
        }
    } else if state.tool == PaintTool::Fillet {
        // 4-F. 個別コーナーフィレットツール（左ドラッグで半径、クリックでトグル、Alt+クリックで丸/面取り切替、右クリックでリセット）
        if !is_panning && response.clicked_by(PointerButton::Secondary)
            && let Some(pos) = pointer_pos
            && let Some(corner) = find_nearest_corner(pos)
        {
            let snap = state.doc.clone();
            let mut removed = false;
            for sp in symmetry_points(corner.point, state.doc.symmetry) {
                if state.doc.remove_corner_override(sp, state.cell_size) {
                    removed = true;
                }
            }
            if removed {
                *state.fillet_doc_snapshot = Some(snap);
                result.modified = true;
                result.fillet_ended = true;
                result.fillet_status = Some("角の個別設定をリセットしました".to_string());
            }
        } else if !is_panning && (response.hovered() || response.dragged()) && primary_down
            && let Some(pos) = pointer_pos
        {
            let pt = to_canvas(pos);
            if state.fillet_drag.is_none() {
                if let Some(corner) = find_nearest_corner(pos) {
                    if alt_held {
                        // Alt+左クリック: この角の形状（角丸 <-> 面取り）をトグル
                        let snap = state.doc.clone();
                        let next_style = match corner.style {
                            CornerStyle::Round => CornerStyle::Chamfer,
                            CornerStyle::Chamfer => CornerStyle::Round,
                        };
                        let r = if corner.effective_radius > 0.0 {
                            corner.effective_radius
                        } else {
                            0.5
                        };
                        for sp in symmetry_points(corner.point, state.doc.symmetry) {
                            state.doc.set_corner_override(sp, r, Some(next_style), state.cell_size);
                        }
                        *state.fillet_doc_snapshot = Some(snap);
                        result.modified = true;
                        result.fillet_ended = true;
                        result.fillet_status = Some(match next_style {
                            CornerStyle::Round => "角を「角丸 (R)」に切り替えました".to_string(),
                            CornerStyle::Chamfer => "角を「面取り (C)」に切り替えました".to_string(),
                        });
                    } else {
                        *state.fillet_doc_snapshot = Some(state.doc.clone());
                        *state.fillet_drag = Some(FilletDrag {
                            corner: corner.point,
                            initial_radius: corner.effective_radius,
                            style: corner.has_override.then_some(corner.style),
                            dragged: false,
                        });
                    }
                }
            } else if let Some(mut drag) = *state.fillet_drag {
                let dist_canvas = (pt[0] - drag.corner[0]).hypot(pt[1] - drag.corner[1]);
                let dist_px = dist_canvas as f32 * scale;
                if dist_px > 5.0 {
                    drag.dragged = true;
                    // ドラッグ距離をセルサイズ比の半径へ変換（5%刻みで扱いやすく）
                    let raw = (dist_canvas / state.cell_size.max(1.0)).clamp(0.0, MAX_CORNER);
                    let snapped = (raw * 20.0).round() / 20.0;
                    for sp in symmetry_points(drag.corner, state.doc.symmetry) {
                        state
                            .doc
                            .set_corner_override(sp, snapped, drag.style, state.cell_size);
                    }
                    result.modified = true;
                    result.fillet_status = Some(format!("角の半径: {:.0}%", snapped * 100.0));
                    *state.fillet_drag = Some(drag);
                }
            }
        } else if !primary_down
            && let Some(drag) = state.fillet_drag.take()
        {
            if !drag.dragged {
                // 動かさずにクリックしただけなら「丸める (50%) <-> 直角固定 (0%)」トグル
                let next_r = if drag.initial_radius > 0.01 { 0.0 } else { 0.5 };
                for sp in symmetry_points(drag.corner, state.doc.symmetry) {
                    state
                        .doc
                        .set_corner_override(sp, next_r, drag.style, state.cell_size);
                }
                result.modified = true;
                result.fillet_status = Some(if next_r == 0.0 {
                    "角を直角（0%）に固定しました".to_string()
                } else {
                    "角を 50% 丸めました（ドラッグで自由調整）".to_string()
                });
            }
            result.fillet_ended = true;
        }
    } else if state.tool == PaintTool::Guide {
        // 4-G. 作図ガイドツール（左ドラッグで図形配置、右クリックで最寄りガイドを削除）
        let snap_radius = (14.0 / scale.max(0.1)) as f64;
        if !is_panning
            && response.clicked_by(PointerButton::Secondary)
            && let Some(pos) = pointer_pos
        {
            let pt = to_canvas(pos);
            let hit_tol = (16.0 / scale.max(0.1)) as f64;
            if let Some((idx, _)) = state
                .doc
                .guides
                .iter()
                .enumerate()
                .map(|(i, g)| (i, g.hit_distance(pt)))
                .filter(|(_, d)| *d <= hit_tol)
                .min_by(|a, b| a.1.total_cmp(&b.1))
            {
                result.remove_guide_index = Some(idx);
            }
        } else if !is_panning
            && (response.hovered() || response.dragged())
            && primary_down
            && let Some(pos) = pointer_pos
        {
            let raw_pt = to_canvas(pos);
            let (pt, snapped) = if state.guide_snap {
                snap_guide_point(raw_pt, state.cells, &state.doc.guides, snap_radius)
            } else {
                (raw_pt, false)
            };
            match state.guide_drag {
                None => {
                    *state.guide_drag = Some(GuideDrag {
                        start: pt,
                        current: pt,
                        snapped_start: snapped,
                        snapped_current: snapped,
                    });
                }
                Some(drag) => {
                    drag.current = pt;
                    drag.snapped_current = snapped;
                }
            }
        } else if !primary_down
            && let Some(drag) = state.guide_drag.take()
            && let Some(shape) = build_guide_shape(state.guide_kind, drag.start, drag.current)
        {
            if state.guide_symmetry {
                result.added_guides = symmetry_guide_shapes(&shape, state.doc.symmetry);
            } else {
                result.added_guides = vec![shape];
            }
        }
    } else if state.tool == PaintTool::Bucket {
        // 4-A. バケツ塗り（クリック時に連結領域を一括塗り／右クリック・Alt+左で一括消去）
        let primary_clicked = response.clicked_by(PointerButton::Primary);
        let secondary_clicked = response.clicked_by(PointerButton::Secondary);
        if !is_panning
            && (primary_clicked || secondary_clicked)
            && let Some(pos) = pointer_pos
        {
            let erase = secondary_clicked || (primary_clicked && alt_held);
            let new_color = if erase {
                None
            } else {
                Some(state.active_color_hex)
            };
            let snapshot = state.doc.fills.clone();
            let pt = to_canvas(pos);
            let mut any_changed = false;
            for sp in symmetry_points(pt, state.doc.symmetry) {
                if let Some(idx) = state.spatial.hit_test(sp, state.cells) {
                    if state.doc.guides_only && !state.doc.guides.is_empty() {
                        let cell_id = &state.cells[idx].id;
                        let changed = match new_color {
                            Some(c) => {
                                let diff = state.doc.fills.get(cell_id).map(String::as_str) != Some(c);
                                if diff {
                                    state.doc.fills.insert(cell_id.clone(), c.to_string());
                                }
                                diff
                            }
                            None => state.doc.fills.remove(cell_id).is_some(),
                        };
                        if changed {
                            any_changed = true;
                        }
                    } else if flood_fill(
                        state.cells,
                        state.adjacency,
                        &mut state.doc.fills,
                        idx,
                        new_color,
                    ) {
                        any_changed = true;
                    }
                }
            }
            if any_changed {
                *state.stroke_snapshot = Some(snapshot);
                *state.stroke_changed = true;
                result.modified = true;
                result.stroke_ended = true;
            }
        }
    } else if state.tool == PaintTool::Select {
        // 4-D. 範囲選択・移動・複製
        if response.clicked_by(PointerButton::Secondary) {
            state.selection.clear();
        }
        let is_dragging = !is_panning && (response.hovered() || response.dragged()) && primary_down;
        if is_dragging && let Some(pos) = pointer_pos {
            let pt = to_canvas(pos);
            if state.select_drag.is_none() {
                let on_selection = state
                    .spatial
                    .hit_test(pt, state.cells)
                    .is_some_and(|i| state.selection.contains(&i));
                *state.select_drag = Some(if on_selection {
                    SelectDrag::Moving {
                        start: pt,
                        duplicate: command_held,
                    }
                } else {
                    SelectDrag::Selecting { start: pt }
                });
                result.stroke_started = true;
            }
            *state.last_paint_pos = Some(pt);
        } else if !primary_down && let Some(drag) = state.select_drag.take() {
            let end = state.last_paint_pos.take();
            match drag {
                SelectDrag::Selecting { start } => {
                    *state.selection =
                        select_in_rect(state.cells, state.spatial, start, end.unwrap_or(start));
                }
                SelectDrag::Moving { start, duplicate } => {
                    if let Some((dx, dy)) =
                        snapped_offset(state.cells, state.spatial, start, end.unwrap_or(start))
                        && (dx.abs() > 1e-9 || dy.abs() > 1e-9)
                    {
                        let (fills, selection) = transform_selection(
                            state.cells,
                            state.spatial,
                            &state.doc.fills,
                            state.selection,
                            SelectionTransform::Translate(dx, dy),
                            duplicate,
                        );
                        if fills != state.doc.fills {
                            *state.stroke_snapshot =
                                Some(std::mem::replace(&mut state.doc.fills, fills));
                            *state.stroke_changed = true;
                            result.modified = true;
                        }
                        *state.selection = selection;
                    }
                }
            }
            result.stroke_ended = true;
        }
        // Ctrl+クリック：同じ色のつながり（未塗りなら未塗りのつながり）を選択する
        if !is_panning
            && command_held
            && response.clicked_by(PointerButton::Primary)
            && let Some(pos) = pointer_pos
            && let Some(idx) = state.spatial.hit_test(to_canvas(pos), state.cells)
        {
            *state.selection =
                connected_region(state.cells, state.adjacency, &state.doc.fills, idx);
            state.selection.sort_unstable();
        }
    } else if eraser_region_mode {
        // 4-E. 消しゴム＋Ctrl+クリックで、同じ色のつながりを一括消去（対称モードにも従う）
        if !is_panning
            && response.clicked_by(PointerButton::Primary)
            && let Some(pos) = pointer_pos
        {
            let snapshot = state.doc.fills.clone();
            let mut any_changed = false;
            for sp in symmetry_points(to_canvas(pos), state.doc.symmetry) {
                if let Some(idx) = state.spatial.hit_test(sp, state.cells)
                    && state.doc.fills.contains_key(&state.cells[idx].id)
                    && flood_fill(state.cells, state.adjacency, &mut state.doc.fills, idx, None)
                {
                    any_changed = true;
                }
            }
            if any_changed {
                *state.stroke_snapshot = Some(snapshot);
                *state.stroke_changed = true;
                result.modified = true;
                result.stroke_ended = true;
            }
        }
    } else if let Some(kind) = state.tool.shape_kind() {
        // 4-C. 図形ツール（ドラッグで範囲を決め、離した時点で一括確定）
        let is_dragging_shape = !is_panning
            && (response.hovered() || response.dragged())
            && (primary_down || secondary_down);
        if is_dragging_shape && let Some(pos) = pointer_pos {
            let pt = to_canvas(pos);
            if state.shape_start.is_none() {
                let erase = secondary_down || (primary_down && alt_held);
                *state.shape_start = Some((pt, erase));
                result.stroke_started = true;
            }
            *state.last_paint_pos = Some(pt);
        } else if !primary_down
            && !secondary_down
            && let Some((start, erase)) = state.shape_start.take()
        {
            let end = state.last_paint_pos.take().unwrap_or(start);
            let indices = shape_cell_indices(
                kind,
                start,
                end,
                state.cells,
                state.spatial,
                state.doc.symmetry,
            );
            let snapshot = state.doc.fills.clone();
            let mut changed = false;
            for idx in indices {
                let id = &state.cells[idx].id;
                if erase {
                    changed |= state.doc.fills.remove(id).is_some();
                } else if state.doc.fills.get(id).map(String::as_str) != Some(state.active_color_hex)
                {
                    state
                        .doc
                        .fills
                        .insert(id.clone(), state.active_color_hex.to_string());
                    changed = true;
                }
            }
            if changed {
                *state.stroke_snapshot = Some(snapshot);
                *state.stroke_changed = true;
                result.modified = true;
            }
            result.stroke_ended = true;
        }
    } else {
        // 4-B. 塗り／消しゴム操作（ドラッグ間の線分補間あり）
        let is_painting_action = !is_panning
            && (response.hovered() || response.dragged())
            && (primary_down || secondary_down)
            && pointer_pos.is_some();

        if is_painting_action {
            if state.stroke_snapshot.is_none() {
                *state.stroke_snapshot = Some(state.doc.fills.clone());
                *state.stroke_changed = false;
                *state.last_paint_pos = None;
                result.stroke_started = true;
            }

            let erase =
                secondary_down || state.tool == PaintTool::Eraser || (primary_down && alt_held);
            if let Some(pos) = pointer_pos {
                let curr_pt = to_canvas(pos);
                let sample_points =
                    interpolate_points(*state.last_paint_pos, curr_pt, state.cell_size);
                *state.last_paint_pos = Some(curr_pt);

                let size = if erase {
                    state.eraser_size
                } else {
                    state.brush_size
                };
                for sample in sample_points {
                    let sym_pts = symmetry_points(sample, state.doc.symmetry);
                    for sp in sym_pts {
                        for idx in brush_cells(
                            sp,
                            size,
                            state.cell_size,
                            state.cells,
                            state.spatial,
                            state.adjacency,
                        ) {
                            let cell_id = &state.cells[idx].id;
                            if erase {
                                if state.doc.fills.remove(cell_id).is_some() {
                                    *state.stroke_changed = true;
                                    result.modified = true;
                                }
                            } else {
                                let needs_update = state
                                    .doc
                                    .fills
                                    .get(cell_id)
                                    .map(|c| c.as_str() != state.active_color_hex)
                                    .unwrap_or(true);
                                if needs_update {
                                    state.doc.fills.insert(
                                        cell_id.clone(),
                                        state.active_color_hex.to_string(),
                                    );
                                    *state.stroke_changed = true;
                                    result.modified = true;
                                }
                            }
                        }
                    }
                }
            }
        } else if state.stroke_snapshot.is_some() && !primary_down && !secondary_down {
            *state.last_paint_pos = None;
            result.stroke_ended = true;
        }
    }

    // 5. 描画処理（outer_rect でクリップ）
    let painter = ui.painter_at(outer_rect);

    // キャンバス領域外の背景を少し暗くして境界を明確にする
    painter.rect_filled(outer_rect, 0.0, Color32::from_rgb(18, 20, 26));

    // 5-1. キャンバス背景
    let canvas_painter = ui.painter_at(canvas_rect.intersect(outer_rect));
    draw_background(&canvas_painter, canvas_rect, state.doc.background);

    // 5-1b. 下絵（キャンバスに収まるよう縦横比を保って中央に配置＋拡大率・オフセット反映）
    if let Some(u) = state.underlay {
        let side = canvas_rect.width();
        let base_size = if u.aspect >= 1.0 {
            Vec2::new(side, side / u.aspect)
        } else {
            Vec2::new(side * u.aspect, side)
        };
        let size = base_size * u.scale.clamp(0.1, 4.0);
        let center = canvas_rect.center() + Vec2::new(u.offset_x * side, u.offset_y * side);
        let rect = Rect::from_center_size(center, size);
        canvas_painter.image(
            u.texture,
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::from_white_alpha((u.opacity.clamp(0.0, 1.0) * 255.0) as u8),
        );
    }

    // 5-2. 塗り済みセルを単一メッシュで GPU へ一括投入（仕上がりプレビュー時はラスタライズ済みテクスチャを描画）
    if result.modified {
        state.fill_cache.invalidate();
    }
    state
        .fill_cache
        .ensure(state.render_rev, state.doc, state.cells, state.meshes);
    if let Some(finish_tex) = state.canvas_finish_tex {
        canvas_painter.image(
            finish_tex,
            canvas_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        let fill_mesh = state.fill_cache.placed_mesh(canvas_rect, None);
        if !fill_mesh.is_empty() {
            canvas_painter.add(Shape::Mesh(fill_mesh));
        }
    }

    // 5-3. ホバープレビュー（パン中・ドラッグ中でないとき、選択・フィレット・作図ツール以外）
    if response.hovered()
        && !matches!(
            state.tool,
            PaintTool::Select | PaintTool::Fillet | PaintTool::Guide
        )
        && !is_panning
        && !space_held
        && !primary_down
        && !secondary_down
        && let Some(hover_pos) = response.hover_pos()
    {
        let pt = to_canvas(hover_pos);
        let mut hover_mesh = Mesh::default();

        if eyedropper_held {
            if let Some(idx) = state.spatial.hit_test(pt, state.cells) {
                append_cell_mesh(
                    &mut hover_mesh,
                    &state.meshes[idx],
                    Color32::from_rgba_unmultiplied(255, 255, 255, 90),
                    to_screen,
                );
            }
        } else if eraser_region_mode {
            // 消える予定のつながりを示す
            let erase_color = Color32::from_rgba_unmultiplied(239, 68, 68, 110);
            for sp in symmetry_points(pt, state.doc.symmetry) {
                if let Some(idx) = state.spatial.hit_test(sp, state.cells)
                    && state.doc.fills.contains_key(&state.cells[idx].id)
                {
                    for i in connected_region(state.cells, state.adjacency, &state.doc.fills, idx) {
                        append_cell_mesh(&mut hover_mesh, &state.meshes[i], erase_color, to_screen);
                    }
                }
            }
        } else {
            let sym_pts = symmetry_points(pt, state.doc.symmetry);
            let erase_preview = state.tool == PaintTool::Eraser || alt_held;
            let preview_color = if erase_preview {
                Color32::from_rgba_unmultiplied(239, 68, 68, 70)
            } else if let Some([r, g, b, _]) = parse_hex_color(state.active_color_hex) {
                Color32::from_rgba_unmultiplied(r, g, b, 90)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 60)
            };
            // ペン・消しゴムは太さぶんの範囲、バケツ・図形はカーソル下の 1 マスを示す
            let size = match state.tool {
                PaintTool::Brush | PaintTool::Eraser if erase_preview => state.eraser_size,
                PaintTool::Brush => state.brush_size,
                _ => 1,
            };
            let radius = brush_radius(size, state.cell_size) as f32 * scale;
            for sp in sym_pts {
                for idx in brush_cells(
                    sp,
                    size,
                    state.cell_size,
                    state.cells,
                    state.spatial,
                    state.adjacency,
                ) {
                    append_cell_mesh(
                        &mut hover_mesh,
                        &state.meshes[idx],
                        preview_color,
                        to_screen,
                    );
                }
                if radius > 0.0 {
                    canvas_painter.circle_stroke(
                        to_screen([sp[0] as f32, sp[1] as f32]),
                        radius,
                        Stroke::new(1.0, Color32::from_white_alpha(160)),
                    );
                }
            }
        }
        if !hover_mesh.is_empty() {
            canvas_painter.add(Shape::mesh(hover_mesh));
        }
    }

    // 5-3a. 選択ツール＋Ctrl：選択されるつながりを示す
    if response.hovered()
        && state.tool == PaintTool::Select
        && command_held
        && !is_panning
        && !primary_down
        && let Some(hover_pos) = response.hover_pos()
        && let Some(idx) = state.spatial.hit_test(to_canvas(hover_pos), state.cells)
    {
        let mut mesh = Mesh::default();
        for i in connected_region(state.cells, state.adjacency, &state.doc.fills, idx) {
            append_cell_mesh(
                &mut mesh,
                &state.meshes[i],
                SELECTION_ACCENT.gamma_multiply(0.35),
                to_screen,
            );
        }
        canvas_painter.add(Shape::mesh(mesh));
    }

    // 5-3b. 図形ツールのドラッグ中プレビュー（対象セル＋図形の輪郭）
    if let (Some(kind), Some((start, erase)), Some(end)) = (
        state.tool.shape_kind(),
        *state.shape_start,
        *state.last_paint_pos,
    ) {
        let preview_color = if erase {
            Color32::from_rgba_unmultiplied(239, 68, 68, 90)
        } else if let Some([r, g, b, _]) = parse_hex_color(state.active_color_hex) {
            Color32::from_rgba_unmultiplied(r, g, b, 140)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 80)
        };
        let mut mesh = Mesh::default();
        for idx in shape_cell_indices(kind, start, end, state.cells, state.spatial, state.doc.symmetry)
        {
            append_cell_mesh(&mut mesh, &state.meshes[idx], preview_color, to_screen);
        }
        if !mesh.is_empty() {
            canvas_painter.add(Shape::mesh(mesh));
        }
        let outline = Stroke::new(1.5, Color32::from_rgba_unmultiplied(255, 255, 255, 200));
        let a = to_screen([start[0] as f32, start[1] as f32]);
        let b = to_screen([end[0] as f32, end[1] as f32]);
        match kind {
            ShapeKind::Line => {
                canvas_painter.line_segment([a, b], outline);
            }
            ShapeKind::Rect => {
                canvas_painter.rect_stroke(
                    Rect::from_two_pos(a, b),
                    0.0,
                    outline,
                    egui::StrokeKind::Middle,
                );
            }
            ShapeKind::Ellipse => {
                let r = Rect::from_two_pos(a, b);
                let pts: Vec<Pos2> = (0..64)
                    .map(|i| {
                        let t = i as f32 / 64.0 * std::f32::consts::TAU;
                        Pos2::new(
                            r.center().x + r.width() * 0.5 * t.cos(),
                            r.center().y + r.height() * 0.5 * t.sin(),
                        )
                    })
                    .collect();
                canvas_painter.add(Shape::closed_line(pts, outline));
            }
        }
    }

    // 5-3e. 作図ガイド線の表示と、作図ツール使用時のプレビュー・スナップ点表示
    if (state.show_grid_lines || state.tool == PaintTool::Guide) && !state.doc.guides.is_empty() {
        let stroke = Stroke::new(
            if state.tool == PaintTool::Guide { 1.4 } else { 1.0 },
            Color32::from_rgba_unmultiplied(56, 189, 248, 175),
        );
        for g in &state.doc.guides {
            draw_guide_shape(&canvas_painter, g, stroke, &to_screen);
        }
    }
    if state.tool == PaintTool::Guide {
        let snap_radius = (14.0 / scale.max(0.1)) as f64;
        if let Some(drag) = *state.guide_drag {
            if let Some(shape) = build_guide_shape(state.guide_kind, drag.start, drag.current) {
                let preview_shapes = if state.guide_symmetry {
                    symmetry_guide_shapes(&shape, state.doc.symmetry)
                } else {
                    vec![shape]
                };
                let preview_stroke = Stroke::new(1.8, Color32::from_rgb(125, 211, 252));
                for s in &preview_shapes {
                    draw_guide_shape(&canvas_painter, s, preview_stroke, &to_screen);
                }
            }
            let a = to_screen([drag.start[0] as f32, drag.start[1] as f32]);
            let b = to_screen([drag.current[0] as f32, drag.current[1] as f32]);
            canvas_painter.circle_filled(
                a,
                4.0,
                if drag.snapped_start {
                    Color32::from_rgb(250, 204, 21)
                } else {
                    Color32::from_rgb(56, 189, 248)
                },
            );
            canvas_painter.circle_filled(
                b,
                4.0,
                if drag.snapped_current {
                    Color32::from_rgb(250, 204, 21)
                } else {
                    Color32::from_rgb(56, 189, 248)
                },
            );
        } else if response.hovered()
            && !is_panning
            && let Some(pos) = response.hover_pos()
        {
            let raw = to_canvas(pos);
            let (pt, snapped) = if state.guide_snap {
                snap_guide_point(raw, state.cells, &state.doc.guides, snap_radius)
            } else {
                (raw, false)
            };
            if snapped {
                let sp = to_screen([pt[0] as f32, pt[1] as f32]);
                canvas_painter.circle_stroke(
                    sp,
                    6.0,
                    Stroke::new(1.5, Color32::from_rgb(250, 204, 21)),
                );
            }
        }
    }

    // 5-3d. フィレットツールのベクター輪郭オーバーレイ（高ズームでも鮮明）と角ハンドル表示
    if state.tool == PaintTool::Fillet && !fillet_corners.is_empty() {
        draw_fillet_vector_outline(
            &canvas_painter,
            state.doc,
            state.cells,
            state.cell_size,
            &to_screen,
        );
        let hovered_corner = response
            .hover_pos()
            .and_then(&find_nearest_corner)
            .map(|c| c.point);
        let active_pt = state.fillet_drag.map(|d| d.corner).or(hovered_corner);

        for c in &fillet_corners {
            let sp = to_screen([c.point[0] as f32, c.point[1] as f32]);
            let is_active = active_pt
                .is_some_and(|p| (p[0] - c.point[0]).hypot(p[1] - c.point[1]) < 1.0);
            let r_px = if is_active {
                7.0
            } else if c.has_override {
                5.5
            } else {
                4.2
            };
            let fill = if c.has_override {
                Color32::from_rgb(250, 204, 21) // 個別指定あり: 鮮やかな黄
            } else if c.is_outer {
                Color32::from_rgb(56, 189, 248) // 外角: シアン
            } else {
                Color32::from_rgb(244, 114, 182) // 内角: ピンク
            };
            canvas_painter.circle_filled(sp, r_px, fill);
            canvas_painter.circle_stroke(
                sp,
                r_px,
                Stroke::new(if is_active { 2.0 } else { 1.2 }, Color32::WHITE),
            );
            if is_active {
                let prefix = match c.style {
                    CornerStyle::Round => "R",
                    CornerStyle::Chamfer => "C",
                };
                let label = if c.effective_radius <= 0.001 {
                    "直角 (0%)".to_string()
                } else {
                    format!("{prefix} {:.0}%", c.effective_radius * 100.0)
                };
                let text_pos = sp + Vec2::new(10.0, -12.0);
                let galley = canvas_painter.layout_no_wrap(
                    label,
                    egui::FontId::proportional(12.0),
                    Color32::WHITE,
                );
                let bg_rect =
                    Rect::from_min_size(text_pos - Vec2::new(4.0, 2.0), galley.size() + Vec2::new(8.0, 4.0));
                canvas_painter.rect_filled(bg_rect, 4.0, Color32::from_black_alpha(190));
                canvas_painter.galley(text_pos, galley, Color32::WHITE);
            }
        }
    }

    // 5-3c. 選択範囲の表示と、移動・矩形選択中のプレビュー
    if state.tool == PaintTool::Select || !state.selection.is_empty() {
        let mut shown_selection: Option<Vec<usize>> = None;
        match (*state.select_drag, *state.last_paint_pos) {
            (Some(SelectDrag::Selecting { start }), Some(end)) => {
                let a = to_screen([start[0] as f32, start[1] as f32]);
                let b = to_screen([end[0] as f32, end[1] as f32]);
                let r = Rect::from_two_pos(a, b);
                canvas_painter.rect_filled(r, 0.0, SELECTION_ACCENT.gamma_multiply(0.12));
                canvas_painter.rect_stroke(
                    r,
                    0.0,
                    Stroke::new(1.0, SELECTION_ACCENT),
                    egui::StrokeKind::Middle,
                );
            }
            (Some(SelectDrag::Moving { start, duplicate }), Some(end)) => {
                if let Some((dx, dy)) = snapped_offset(state.cells, state.spatial, start, end) {
                    let (fills, selection) = transform_selection(
                        state.cells,
                        state.spatial,
                        &state.doc.fills,
                        state.selection,
                        SelectionTransform::Translate(dx, dy),
                        duplicate,
                    );
                    // 移動元を暗くし、移動先の色を重ねて表示する
                    let mut mesh = Mesh::default();
                    if !duplicate {
                        for &idx in state.selection.iter() {
                            if let (Some(cell), Some(cell_mesh)) =
                                (state.cells.get(idx), state.meshes.get(idx))
                                && state.doc.fills.contains_key(&cell.id)
                            {
                                append_cell_mesh(
                                    &mut mesh,
                                    cell_mesh,
                                    Color32::from_black_alpha(140),
                                    to_screen,
                                );
                            }
                        }
                    }
                    for &idx in &selection {
                        if let (Some(cell), Some(cell_mesh)) =
                            (state.cells.get(idx), state.meshes.get(idx))
                            && let Some([r, g, b, a]) =
                                fills.get(&cell.id).and_then(|h| parse_hex_color(h))
                        {
                            append_cell_mesh(
                                &mut mesh,
                                cell_mesh,
                                Color32::from_rgba_unmultiplied(r, g, b, a),
                                to_screen,
                            );
                        }
                    }
                    if !mesh.is_empty() {
                        canvas_painter.add(Shape::mesh(mesh));
                    }
                    shown_selection = Some(selection);
                }
            }
            _ => {}
        }
        let sel = shown_selection.as_deref().unwrap_or(state.selection.as_slice());
        if !sel.is_empty() {
            let mut tint = Mesh::default();
            for &idx in sel {
                if let Some(cell_mesh) = state.meshes.get(idx) {
                    append_cell_mesh(
                        &mut tint,
                        cell_mesh,
                        SELECTION_ACCENT.gamma_multiply(0.18),
                        to_screen,
                    );
                }
            }
            canvas_painter.add(Shape::mesh(tint));
            let stroke = Stroke::new(1.5, SELECTION_ACCENT);
            for &idx in sel {
                let Some(cell_mesh) = state.meshes.get(idx) else {
                    continue;
                };
                let pts: Vec<Pos2> = cell_mesh.vertices.iter().map(|&v| to_screen(v)).collect();
                if pts.len() >= 3 {
                    canvas_painter.add(Shape::closed_line(pts, stroke));
                }
            }
        }
    }

    // 5-4. グリッド線（高密度でセルが極小のときは自動で省略し、ズームイン時に表示）
    if state.show_grid_lines {
        let cell_px = state.cell_size as f32 * scale;
        if cell_px >= 4.0 {
            let alpha = if cell_px < 8.0 { 24 } else { 48 };
            let line_color = match state.doc.background {
                Background::White => Color32::from_rgba_unmultiplied(15, 23, 42, alpha),
                Background::Black | Background::Transparent => {
                    Color32::from_rgba_unmultiplied(226, 232, 240, alpha)
                }
            };
            let stroke = Stroke::new(1.0, line_color);
            let clip_rect = canvas_rect.intersect(outer_rect);
            for mesh in state.meshes {
                let n = mesh.vertices.len();
                if n < 3 {
                    continue;
                }
                let min_p = to_screen([mesh.bbox.min_x as f32, mesh.bbox.min_y as f32]);
                let max_p = to_screen([mesh.bbox.max_x as f32, mesh.bbox.max_y as f32]);
                if max_p.x < clip_rect.min.x
                    || min_p.x > clip_rect.max.x
                    || max_p.y < clip_rect.min.y
                    || min_p.y > clip_rect.max.y
                {
                    continue;
                }
                let pts: Vec<Pos2> = mesh.vertices.iter().map(|&v| to_screen(v)).collect();
                canvas_painter.add(Shape::closed_line(pts, stroke));
            }
        }
    }

    // 5-4b. 対称ガイド（鏡映軸は直線、回転対称は中心からの放射線）
    if state.show_grid_lines && state.doc.symmetry != Symmetry::None {
        let guide = Stroke::new(1.0, Color32::from_rgba_unmultiplied(244, 114, 182, 120));
        let center = [CANVAS_CENTER, CANVAS_CENTER];
        let center_f = [CANVAS_CENTER as f32, CANVAS_CENTER as f32];
        let radius = CANVAS_SIZE * 0.5;
        let at = |deg: f64, r: f64| -> [f32; 2] {
            let a = deg.to_radians();
            [
                (center[0] + r * a.cos()) as f32,
                (center[1] + r * a.sin()) as f32,
            ]
        };
        let (mirror_axes, spokes): (Vec<f64>, u32) = match state.doc.symmetry {
            Symmetry::None => (vec![], 0),
            Symmetry::Horizontal => (vec![90.0], 0),
            Symmetry::Vertical => (vec![0.0], 0),
            Symmetry::Both => (vec![0.0, 90.0], 0),
            Symmetry::Rotate180 => (vec![], 2),
            Symmetry::Rotate4 => (vec![], 4),
            Symmetry::Rotate6 => (vec![], 6),
            Symmetry::Rotate8 => (vec![], 8),
            Symmetry::Kaleido4 => ((0..4).map(|k| k as f64 * 45.0).collect(), 0),
            Symmetry::Kaleido6 => ((0..6).map(|k| k as f64 * 30.0).collect(), 0),
        };
        for deg in mirror_axes {
            canvas_painter.line_segment(
                [
                    to_screen(at(deg, radius)),
                    to_screen(at(deg + 180.0, radius)),
                ],
                guide,
            );
        }
        for k in 0..spokes {
            let deg = -90.0 + 360.0 * k as f64 / spokes as f64;
            canvas_painter.line_segment([to_screen(center_f), to_screen(at(deg, radius))], guide);
        }
        canvas_painter.circle_filled(to_screen(center_f), 2.5, guide.color);
    }

    // 5-5. キャンバス外枠
    painter.rect_stroke(
        canvas_rect,
        0.0,
        Stroke::new(1.0, Color32::from_gray(80)),
        egui::StrokeKind::Inside,
    );

    result
}

/// 前回位置から現在位置までをセルサイズに応じた間隔で補間し、高速ドラッグの抜けを防ぐ。
fn interpolate_points(prev: Option<Point>, curr: Point, cell_size: f64) -> Vec<Point> {
    let Some(p0) = prev else {
        return vec![curr];
    };
    let dx = curr[0] - p0[0];
    let dy = curr[1] - p0[1];
    let dist = (dx * dx + dy * dy).sqrt();
    let step = (cell_size * 0.5).clamp(2.5, 12.0);
    let steps = (dist / step).ceil().clamp(1.0, 128.0) as usize;
    let mut out = Vec::with_capacity(steps);
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        out.push([p0[0] + dx * t, p0[1] + dy * t]);
    }
    out
}

fn append_cell_mesh<F>(dst: &mut Mesh, src: &CellRenderMesh, color: Color32, to_screen: F)
where
    F: Fn([f32; 2]) -> Pos2,
{
    if src.indices.is_empty() {
        return;
    }
    let base = dst.vertices.len() as u32;
    for &v in &src.vertices {
        dst.vertices.push(egui::epaint::Vertex {
            pos: to_screen(v),
            uv: egui::epaint::WHITE_UV,
            color,
        });
    }
    for &i in &src.indices {
        dst.indices.push(base + i);
    }
}

fn draw_background(painter: &egui::Painter, rect: Rect, bg: Background) {
    match bg {
        Background::White => {
            painter.rect_filled(rect, 0.0, Color32::WHITE);
        }
        Background::Black => {
            painter.rect_filled(rect, 0.0, Color32::BLACK);
        }
        Background::Transparent => {
            let tile = 16.0_f32;
            let light = Color32::from_rgb(56, 60, 68);
            let dark = Color32::from_rgb(42, 46, 54);
            painter.rect_filled(rect, 0.0, dark);

            let cols = (rect.width() / tile).ceil() as usize;
            let rows = (rect.height() / tile).ceil() as usize;
            let mut mesh = Mesh::default();
            for r in 0..rows {
                for c in 0..cols {
                    if (r + c) % 2 == 0 {
                        continue;
                    }
                    let x0 = rect.min.x + c as f32 * tile;
                    let y0 = rect.min.y + r as f32 * tile;
                    let x1 = (x0 + tile).min(rect.max.x);
                    let y1 = (y0 + tile).min(rect.max.y);
                    mesh.add_colored_rect(
                        Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)),
                        light,
                    );
                }
            }
            if !mesh.is_empty() {
                painter.add(Shape::mesh(mesh));
            }
        }
    }
}

/// フィレットツール選択中、結合＋フィレット済みの輪郭をベクター線として鮮明に重ね描きする。
fn draw_fillet_vector_outline(
    painter: &egui::Painter,
    doc: &Document,
    cells: &[Cell],
    cell_size: f64,
    to_screen: &impl Fn([f32; 2]) -> Pos2,
) {
    let opts = doc.export;
    let radius = opts.corner.clamp(0.0, MAX_CORNER) * cell_size;
    let fills = doc.visible_fills();
    let counts = build_vertex_color_counts(fills.as_ref(), cells);
    let mut grouped: std::collections::BTreeMap<&str, Vec<&Cell>> =
        std::collections::BTreeMap::new();
    for cell in cells {
        if let Some(hex) = fills.get(&cell.id) {
            grouped.entry(hex.as_str()).or_default().push(cell);
        }
    }
    let stroke_dark = Stroke::new(2.4, Color32::from_black_alpha(120));
    let stroke_light = Stroke::new(1.2, Color32::from_rgba_unmultiplied(255, 255, 255, 210));

    for (_hex, group_cells) in grouped {
        let shapes = if opts.merge_same_color {
            merged_shapes_for_export(&group_cells, &opts, cell_size, &counts)
        } else {
            let polys: Vec<Vec<Point>> = group_cells
                .iter()
                .map(|c| cell_shape(&c.points, opts.gap))
                .collect();
            vec![polys]
        };
        for shape in shapes {
            for contour in shape {
                let cmds = contour_path_styled(
                    &contour,
                    radius,
                    opts.corner_style,
                    opts.corner_target,
                    cell_size,
                    &doc.corner_overrides,
                );
                let mut pts: Vec<Pos2> = Vec::with_capacity(cmds.len() * 4);
                let mut cur = [0.0f64, 0.0];
                for cmd in cmds {
                    match cmd {
                        PathCmd::MoveTo(p) => {
                            pts.push(to_screen([p[0] as f32, p[1] as f32]));
                            cur = p;
                        }
                        PathCmd::LineTo(p) => {
                            pts.push(to_screen([p[0] as f32, p[1] as f32]));
                            cur = p;
                        }
                        PathCmd::QuadTo(c, p) => {
                            const STEPS: usize = 8;
                            for s in 1..=STEPS {
                                let t = s as f64 / STEPS as f64;
                                let u = 1.0 - t;
                                let x = u * u * cur[0] + 2.0 * u * t * c[0] + t * t * p[0];
                                let y = u * u * cur[1] + 2.0 * u * t * c[1] + t * t * p[1];
                                pts.push(to_screen([x as f32, y as f32]));
                            }
                            cur = p;
                        }
                        PathCmd::CubicTo(c1, c2, p) => {
                            const STEPS: usize = 12;
                            for s in 1..=STEPS {
                                let t = s as f64 / STEPS as f64;
                                let u = 1.0 - t;
                                let x = u * u * u * cur[0]
                                    + 3.0 * u * u * t * c1[0]
                                    + 3.0 * u * t * t * c2[0]
                                    + t * t * t * p[0];
                                let y = u * u * u * cur[1]
                                    + 3.0 * u * u * t * c1[1]
                                    + 3.0 * u * t * t * c2[1]
                                    + t * t * t * p[1];
                                pts.push(to_screen([x as f32, y as f32]));
                            }
                            cur = p;
                        }
                        PathCmd::Close => {}
                    }
                }
                if pts.len() >= 3 {
                    painter.add(Shape::closed_line(pts.clone(), stroke_dark));
                    painter.add(Shape::closed_line(pts, stroke_light));
                }
            }
        }
    }
}

/// 作図ガイド図形をキャンバス上へ線画で描画する。
fn draw_guide_shape(
    painter: &egui::Painter,
    guide: &GuideShape,
    stroke: Stroke,
    to_screen: &impl Fn([f32; 2]) -> Pos2,
) {
    for path in guide.to_paths() {
        if path.len() < 2 {
            continue;
        }
        let pts: Vec<Pos2> = path
            .iter()
            .map(|p| to_screen([p[0] as f32, p[1] as f32]))
            .collect();
        painter.add(Shape::line(pts, stroke));
    }
}
