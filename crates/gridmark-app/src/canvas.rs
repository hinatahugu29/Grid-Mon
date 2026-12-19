//! キャンバス描画（メッシュ一括投入）とポインタ操作（ズーム・パン・スポイト・補間塗り）。

use eframe::egui::{
    self, Color32, CursorIcon, Mesh, PointerButton, Pos2, Rect, Sense, Shape, Stroke, Vec2,
};
use gridmark_core::document::{Background, Document, Fills, Symmetry, flood_fill, symmetry_points};
use gridmark_core::geometry::{CellRenderMesh, Point, SpatialIndex, parse_hex_color};
use gridmark_core::grids::Cell;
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
    pub const MAX_ZOOM: f32 = 8.0;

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
}

/// キャンバス描画に必要なコンテキスト。
pub struct CanvasState<'a> {
    pub doc: &'a mut Document,
    pub cells: &'a [Cell],
    pub meshes: &'a [CellRenderMesh],
    pub spatial: &'a SpatialIndex,
    pub adjacency: &'a [Vec<usize>],
    pub view: &'a mut CanvasView,
    pub active_color_hex: &'a str,
    pub tool: PaintTool,
    pub show_grid_lines: bool,
    pub stroke_snapshot: &'a mut Option<Fills>,
    pub stroke_changed: &'a mut bool,
    pub last_paint_pos: &'a mut Option<Point>,
    /// 図形ツールのドラッグ始点と、消去モードかどうか。
    pub shape_start: &'a mut Option<(Point, bool)>,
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
    let primary_down = ui.input(|i| i.pointer.primary_down());
    let secondary_down = ui.input(|i| i.pointer.secondary_down());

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
    let pointer_pos = ui.input(|i| i.pointer.interact_pos());

    if response.hovered() && eyedropper_held && !is_panning {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }

    let is_eyedropper_click = !is_panning
        && (response.hovered() || response.dragged())
        && primary_down
        && eyedropper_held;

    if is_eyedropper_click {
        if let Some(pos) = pointer_pos {
            let pt = to_canvas(pos);
            if let Some(idx) = state.spatial.hit_test(pt, state.cells)
                && let Some(hex) = state.doc.fills.get(&state.cells[idx].id)
                && let Some([r, g, b, _]) = parse_hex_color(hex)
            {
                result.picked_color = Some([r, g, b]);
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
                if let Some(idx) = state.spatial.hit_test(sp, state.cells)
                    && flood_fill(
                        state.cells,
                        state.adjacency,
                        &mut state.doc.fills,
                        idx,
                        new_color,
                    )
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
                let sample_points = interpolate_points(*state.last_paint_pos, curr_pt);
                *state.last_paint_pos = Some(curr_pt);

                for sample in sample_points {
                    let sym_pts = symmetry_points(sample, state.doc.symmetry);
                    for sp in sym_pts {
                        if let Some(idx) = state.spatial.hit_test(sp, state.cells) {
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

    // 5-2. 塗り済みセルを単一メッシュで GPU へ一括投入
    let mut fill_mesh = Mesh::default();
    for (cell, mesh) in state.cells.iter().zip(state.meshes.iter()) {
        let Some(hex) = state.doc.fills.get(&cell.id) else {
            continue;
        };
        let Some([r, g, b, a]) = parse_hex_color(hex) else {
            continue;
        };
        let color = Color32::from_rgba_unmultiplied(r, g, b, a);
        append_cell_mesh(&mut fill_mesh, mesh, color, to_screen);
    }
    if !fill_mesh.is_empty() {
        canvas_painter.add(Shape::mesh(fill_mesh));
    }

    // 5-3. ホバープレビュー（パン中・ドラッグ中でないとき）
    if response.hovered()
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
        } else {
            let sym_pts = symmetry_points(pt, state.doc.symmetry);
            let preview_color = if state.tool == PaintTool::Eraser || alt_held {
                Color32::from_rgba_unmultiplied(239, 68, 68, 70)
            } else if let Some([r, g, b, _]) = parse_hex_color(state.active_color_hex) {
                Color32::from_rgba_unmultiplied(r, g, b, 90)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 60)
            };
            for sp in sym_pts {
                if let Some(idx) = state.spatial.hit_test(sp, state.cells) {
                    append_cell_mesh(
                        &mut hover_mesh,
                        &state.meshes[idx],
                        preview_color,
                        to_screen,
                    );
                }
            }
        }
        if !hover_mesh.is_empty() {
            canvas_painter.add(Shape::mesh(hover_mesh));
        }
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

    // 5-4. グリッド線
    if state.show_grid_lines {
        let line_color = match state.doc.background {
            Background::White => Color32::from_rgba_unmultiplied(15, 23, 42, 48),
            Background::Black | Background::Transparent => {
                Color32::from_rgba_unmultiplied(226, 232, 240, 48)
            }
        };
        let stroke = Stroke::new(1.0, line_color);
        for mesh in state.meshes {
            let n = mesh.vertices.len();
            if n < 3 {
                continue;
            }
            let pts: Vec<Pos2> = mesh.vertices.iter().map(|&v| to_screen(v)).collect();
            canvas_painter.add(Shape::closed_line(pts, stroke));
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

/// 前回位置から現在位置までを一定間隔（論理座標 12.0 単位）で補間し、高速ドラッグの抜けを防ぐ。
fn interpolate_points(prev: Option<Point>, curr: Point) -> Vec<Point> {
    let Some(p0) = prev else {
        return vec![curr];
    };
    let dx = curr[0] - p0[0];
    let dy = curr[1] - p0[1];
    let dist = (dx * dx + dy * dy).sqrt();
    let step = 12.0_f64;
    let steps = (dist / step).ceil().clamp(1.0, 64.0) as usize;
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
