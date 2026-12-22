//! レシピの実行エンジンとグリッドコンテキスト。

use std::collections::{BTreeMap, HashMap};

use crate::arrangement::symmetry_guide_shapes;
use crate::brush::{MAX_BRUSH_SIZE, MIN_BRUSH_SIZE, brush_cells};
use crate::document::{Document, Fills, MAX_LAYERS, flood_fill, symmetry_points};
use crate::export_common::SmoothMode;
use crate::geometry::{SpatialIndex, build_adjacency};
use crate::grids::{Cell, GridParams, generate_cells};
use crate::selection::{
    SelectionTransform, select_in_rect, transform_selection, typical_cell_size,
};
use crate::shapes::{ShapeKind, shape_cell_indices};
use crate::{CANVAS_SIZE, DRAW_SIZE};

use super::schema::{
    ApplyReport, DEFAULT_COLOR, Op, Paint, Recipe, TransformAction, check_point, normalize_color,
    to_canvas,
};

/// グリッドから作るセル・検索用データ一式。
pub struct GridContext {
    pub params: GridParams,
    pub cells: Vec<Cell>,
    pub spatial: SpatialIndex,
    pub adjacency: Vec<Vec<usize>>,
    pub cell_size: f64,
}

impl GridContext {
    pub fn new(params: &GridParams) -> Self {
        Self::from_cells(params.clone(), generate_cells(params))
    }

    pub fn for_document(doc: &Document) -> Self {
        Self::from_cells(doc.grid.clone(), doc.generate_cells())
    }

    fn from_cells(params: GridParams, cells: Vec<Cell>) -> Self {
        let grid_dim = SpatialIndex::recommended_dim(cells.len());
        let spatial = SpatialIndex::build(&cells, CANVAS_SIZE, CANVAS_SIZE, grid_dim);
        let adjacency = build_adjacency(&cells);
        let cell_size = typical_cell_size(&cells);
        Self {
            params,
            cells,
            spatial,
            adjacency,
            cell_size,
        }
    }
}

/// レシピを文書に適用する。
///
/// 書式の誤り（未知の操作など）は JSON の読み込み時に検出される。ここでの問題
/// （不正な色、範囲外の点、存在しないレイヤーなど）は警告として報告し、処理は続ける。
pub fn apply_recipe(doc: &mut Document, recipe: &Recipe) -> ApplyReport {
    let mut report = ApplyReport::default();
    report.warnings.extend(recipe.notes.iter().cloned());
    let mut ctx = GridContext::for_document(doc);
    let mut color = DEFAULT_COLOR.to_string();

    let mut head: Vec<Op> = Vec::new();
    if let Some(g) = &recipe.grid
        && (g.grid_type.is_some() || g.density.is_some())
    {
        head.push(Op::Grid {
            grid_type: g.grid_type,
            density: g.density,
            carry: true,
        });
    }
    if let Some(mode) = recipe.symmetry {
        head.push(Op::Symmetry { mode });
    }
    if let Some(value) = recipe.background {
        head.push(Op::Background { value });
    }
    if let Some(c) = &recipe.color {
        head.push(Op::Color { value: c.clone() });
    }
    if let Some(spec) = recipe.export {
        head.push(Op::Export(spec));
    }

    for op in &head {
        let label = format!("初期設定 {}", op.name());
        let (changed, res) = run_op_with_change_count(doc, &mut ctx, &mut color, op);
        report.cells_changed += changed;
        if let Err(msg) = res {
            report.warnings.push(format!("{label}: {msg}"));
        }
    }

    // 初期設定の guides / guides_only はまとめて 1 回だけグリッド再構築・リマップを行う
    if recipe.guides_only.is_some() || !recipe.guides.is_empty() {
        let mut new_shapes = Vec::new();
        for g in &recipe.guides {
            match g.to_guide_shape() {
                Ok(s) => new_shapes.push(s),
                Err(msg) => report.warnings.push(format!("初期設定 add_guide: {msg}")),
            }
        }
        let guides_only_changed = recipe
            .guides_only
            .is_some_and(|v| doc.guides_only != v);
        if guides_only_changed || !new_shapes.is_empty() {
            let before = doc.fills.clone();
            rebuild_after_guide_change(doc, &mut ctx, |d| {
                if let Some(v) = recipe.guides_only {
                    d.guides_only = v;
                }
                d.guides.extend(new_shapes);
            });
            report.cells_changed += count_changes(&before, &doc.fills);
        }
    }

    for (i, op) in recipe.ops.iter().enumerate() {
        let label = format!("ops[{i}] {}", op.name());
        let (changed, res) = run_op_with_change_count(doc, &mut ctx, &mut color, op);
        report.cells_changed += changed;
        if let Err(msg) = res {
            report.warnings.push(format!("{label}: {msg}"));
        }
        report.ops_applied += 1;
    }
    if doc.guides_only && doc.guides.is_empty() {
        report.warnings.push(
            "guides_only が true ですが作図ガイドが空のため、ベースグリッドを使用しています"
                .into(),
        );
    }
    if !doc.export.merge_same_color && doc.export.smooth_mode != SmoothMode::Off {
        report.warnings.push(
            "merge_same_color が false のため、外殻スムージング（smooth_mode）は適用されません"
                .into(),
        );
    }
    report
}

fn rebuild_after_guide_change(
    doc: &mut Document,
    ctx: &mut GridContext,
    mutate: impl FnOnce(&mut Document),
) {
    let prev = doc.clone();
    let old_cells = ctx.cells.clone();
    mutate(doc);
    *ctx = GridContext::for_document(doc);
    doc.remap_layers_from(&prev, &old_cells, &ctx.cells);
}

fn run_op_with_change_count(
    doc: &mut Document,
    ctx: &mut GridContext,
    color: &mut String,
    op: &Op,
) -> (usize, Result<(), String>) {
    // 塗りに影響しない操作は `doc.fills.clone()` を避ける
    let needs_diff = matches!(
        op,
        Op::Grid { .. }
            | Op::Bucket { .. }
            | Op::Clear
            | Op::Transform { .. }
            | Op::AddLayer { .. }
            | Op::SelectLayer { .. }
            | Op::AddGuide { .. }
            | Op::ClearGuides
            | Op::GuidesOnly { .. }
    );
    if needs_diff {
        let before = doc.fills.clone();
        let res = apply_op(doc, ctx, color, op);
        let changed = count_changes(&before, &doc.fills);
        (changed, res.map(|_| ()))
    } else {
        match apply_op(doc, ctx, color, op) {
            Ok(changed) => (changed, Ok(())),
            Err(e) => (0, Err(e)),
        }
    }
}

fn count_changes(a: &Fills, b: &Fills) -> usize {
    let changed_or_removed = a.iter().filter(|(k, v)| b.get(*k) != Some(*v)).count();
    let added = b.keys().filter(|k| !a.contains_key(*k)).count();
    changed_or_removed + added
}

fn resolve_paint(paint: &Paint, current: &str) -> Result<Option<String>, String> {
    if paint.erase {
        return Ok(None);
    }
    match &paint.color {
        Some(c) => normalize_color(c)
            .map(Some)
            .ok_or_else(|| format!("色 \"{c}\" を読めません（#rrggbb 形式で指定）")),
        None => Ok(Some(current.to_string())),
    }
}

/// 指定セルへ色を設定/消去し、実際に状態が変わったセル数を返す。
fn write_cells(
    fills: &mut Fills,
    cells: &[Cell],
    indices: &[usize],
    color: Option<&str>,
) -> usize {
    let mut changed = 0usize;
    for &idx in indices {
        let id = &cells[idx].id;
        match color {
            Some(c) => {
                if fills.get(id).map(String::as_str) != Some(c) {
                    fills.insert(id.clone(), c.to_string());
                    changed += 1;
                }
            }
            None => {
                if fills.remove(id).is_some() {
                    changed += 1;
                }
            }
        }
    }
    changed
}

fn apply_op(
    doc: &mut Document,
    ctx: &mut GridContext,
    color: &mut String,
    op: &Op,
) -> Result<usize, String> {
    match op {
        Op::Grid {
            grid_type,
            density,
            carry,
        } => {
            let mut params = doc.grid.clone();
            if let Some(t) = grid_type {
                params.grid_type = *t;
            }
            if let Some(d) = density {
                params.density = *d;
            }
            let clamped = params.clamped_density();
            let note = (clamped != params.density).then(|| {
                format!(
                    "密度 {} は範囲外のため {} にしました（{}〜{}）",
                    params.density,
                    clamped,
                    GridParams::MIN_DENSITY,
                    params.max_density()
                )
            });
            params.density = clamped;
            if params != doc.grid {
                let base = doc.clone();
                doc.grid = params;
                let next = GridContext::for_document(doc);
                if *carry {
                    doc.remap_layers_from(&base, &ctx.cells, &next.cells);
                }
                *ctx = next;
            }
            note.map_or(Ok(0), Err)
        }
        Op::Symmetry { mode } => {
            doc.symmetry = *mode;
            Ok(0)
        }
        Op::Background { value } => {
            doc.background = *value;
            Ok(0)
        }
        Op::Color { value } => {
            *color = normalize_color(value)
                .ok_or_else(|| format!("色 \"{value}\" を読めません（#rrggbb 形式で指定）"))?;
            Ok(0)
        }
        Op::Point { at, size, paint } => {
            check_point(*at)?;
            let c = resolve_paint(paint, color)?;
            let size = size.unwrap_or(1).clamp(MIN_BRUSH_SIZE, MAX_BRUSH_SIZE);
            let mut hit = false;
            let mut changed = 0usize;
            for sp in symmetry_points(to_canvas(*at), doc.symmetry) {
                let idx = brush_cells(
                    sp,
                    size,
                    ctx.cell_size,
                    &ctx.cells,
                    &ctx.spatial,
                    &ctx.adjacency,
                );
                hit |= !idx.is_empty();
                changed += write_cells(&mut doc.fills, &ctx.cells, &idx, c.as_deref());
            }
            if hit {
                Ok(changed)
            } else {
                Err(format!("点 {at:?} にセルがありません"))
            }
        }
        Op::Line { points, paint } => {
            if points.len() < 2 {
                return Err("points には 2 点以上が必要です".into());
            }
            points.iter().try_for_each(|p| check_point(*p))?;
            let c = resolve_paint(paint, color)?;
            let mut changed = 0usize;
            for w in points.windows(2) {
                let idx = shape_cell_indices(
                    ShapeKind::Line,
                    to_canvas(w[0]),
                    to_canvas(w[1]),
                    &ctx.cells,
                    &ctx.spatial,
                    doc.symmetry,
                );
                changed += write_cells(&mut doc.fills, &ctx.cells, &idx, c.as_deref());
            }
            Ok(changed)
        }
        Op::Rect { from, to, paint } | Op::Ellipse { from, to, paint } => {
            check_point(*from)?;
            check_point(*to)?;
            let kind = if matches!(op, Op::Rect { .. }) {
                ShapeKind::Rect
            } else {
                ShapeKind::Ellipse
            };
            let c = resolve_paint(paint, color)?;
            let idx = shape_cell_indices(
                kind,
                to_canvas(*from),
                to_canvas(*to),
                &ctx.cells,
                &ctx.spatial,
                doc.symmetry,
            );
            let changed = write_cells(&mut doc.fills, &ctx.cells, &idx, c.as_deref());
            if idx.is_empty() {
                Err("範囲に重心が入るセルがありません（範囲を広げてください）".into())
            } else {
                Ok(changed)
            }
        }
        Op::Circle {
            center,
            radius,
            paint,
        } => {
            check_point(*center)?;
            if !(radius.is_finite() && *radius > 0.0) {
                return Err("radius は正の数で指定してください".into());
            }
            let c = resolve_paint(paint, color)?;
            let a = to_canvas([center[0] - radius, center[1] - radius]);
            let b = to_canvas([center[0] + radius, center[1] + radius]);
            let idx = shape_cell_indices(
                ShapeKind::Ellipse,
                a,
                b,
                &ctx.cells,
                &ctx.spatial,
                doc.symmetry,
            );
            let changed = write_cells(&mut doc.fills, &ctx.cells, &idx, c.as_deref());
            if idx.is_empty() {
                Err("円に重心が入るセルがありません（半径を大きくしてください）".into())
            } else {
                Ok(changed)
            }
        }
        Op::Bucket { at, paint } => {
            check_point(*at)?;
            let c = resolve_paint(paint, color)?;
            let mut hit = false;
            if doc.guides_only && !doc.guides.is_empty() {
                let mut indices = Vec::new();
                for sp in symmetry_points(to_canvas(*at), doc.symmetry) {
                    if let Some(idx) = ctx.spatial.hit_test(sp, &ctx.cells) {
                        hit = true;
                        indices.push(idx);
                    }
                }
                write_cells(&mut doc.fills, &ctx.cells, &indices, c.as_deref());
            } else {
                for sp in symmetry_points(to_canvas(*at), doc.symmetry) {
                    if let Some(idx) = ctx.spatial.hit_test(sp, &ctx.cells) {
                        hit = true;
                        flood_fill(
                            &ctx.cells,
                            &ctx.adjacency,
                            &mut doc.fills,
                            idx,
                            c.as_deref(),
                        );
                    }
                }
            }
            if hit {
                Ok(0)
            } else {
                Err(format!("点 {at:?} にセルがありません"))
            }
        }
        Op::Text {
            rows,
            legend,
            region,
        } => apply_text(
            doc,
            ctx,
            color,
            rows,
            legend,
            region.unwrap_or([0.0, 0.0, 1.0, 1.0]),
        ),
        Op::ReplaceColor { from, to } => {
            let f = normalize_color(from).ok_or_else(|| format!("色 \"{from}\" を読めません"))?;
            let t = normalize_color(to).ok_or_else(|| format!("色 \"{to}\" を読めません"))?;
            let changed = doc.replace_color_in_grid(&ctx.cells, &f, &t);
            if changed == 0 && f != t {
                return Err(format!("{f} は使われていません"));
            }
            Ok(changed)
        }
        Op::Clear => {
            doc.clear_current_grid_fills();
            doc.corner_overrides.clear();
            Ok(0)
        }
        Op::Transform {
            region,
            action,
            dx,
            dy,
            copy,
        } => {
            if !region.iter().all(|v| v.is_finite()) || !dx.is_finite() || !dy.is_finite() {
                return Err("region / dx / dy には有限な数値を指定してください".into());
            }
            let a = to_canvas([region[0], region[1]]);
            let b = to_canvas([region[2], region[3]]);
            let selection = select_in_rect(&ctx.cells, &ctx.spatial, a, b);
            if selection.is_empty() {
                return Err("region に入るセルがありません".into());
            }
            let has_shift =
                *action != TransformAction::Move && (dx.abs() > 1e-9 || dy.abs() > 1e-9);
            let tf = match action {
                TransformAction::FlipH => SelectionTransform::FlipHorizontal,
                TransformAction::FlipV => SelectionTransform::FlipVertical,
                TransformAction::RotateCw => SelectionTransform::RotateCw,
                TransformAction::RotateCcw => SelectionTransform::RotateCcw,
                TransformAction::Move => {
                    SelectionTransform::Translate(dx * DRAW_SIZE, dy * DRAW_SIZE)
                }
            };
            if has_shift {
                let mut isolated = Fills::new();
                for &idx in &selection {
                    let id = &ctx.cells[idx].id;
                    if let Some(c) = doc.fills.get(id) {
                        isolated.insert(id.clone(), c.clone());
                    }
                }
                let (step1_fills, step1_sel) = transform_selection(
                    &ctx.cells,
                    &ctx.spatial,
                    &isolated,
                    &selection,
                    tf,
                    false,
                );
                let (step2_fills, _) = transform_selection(
                    &ctx.cells,
                    &ctx.spatial,
                    &step1_fills,
                    &step1_sel,
                    SelectionTransform::Translate(dx * DRAW_SIZE, dy * DRAW_SIZE),
                    false,
                );
                if !*copy {
                    for &idx in &selection {
                        doc.fills.remove(&ctx.cells[idx].id);
                    }
                }
                for (k, v) in step2_fills {
                    doc.fills.insert(k, v);
                }
            } else {
                let (fills, _) = transform_selection(
                    &ctx.cells,
                    &ctx.spatial,
                    &doc.fills,
                    &selection,
                    tf,
                    *copy,
                );
                doc.fills = fills;
            }
            Ok(0)
        }
        Op::AddLayer { name } => {
            if !doc.add_layer() {
                return Err(format!("レイヤーは最大 {MAX_LAYERS} 枚です"));
            }
            if let Some(n) = name {
                let i = doc.active_layer;
                doc.layers[i].name = n.clone();
            }
            Ok(0)
        }
        Op::SelectLayer { index } => {
            if *index >= doc.layer_count() {
                return Err(format!(
                    "レイヤー {index} はありません（0〜{}）",
                    doc.layer_count() - 1
                ));
            }
            doc.select_layer(*index);
            Ok(0)
        }
        Op::LayerVisible { index, visible } => {
            if *index >= doc.layer_count() {
                return Err(format!("レイヤー {index} はありません"));
            }
            doc.set_layer_visible(*index, *visible);
            Ok(0)
        }
        Op::Export(spec) => {
            spec.apply_to(&mut doc.export)?;
            Ok(0)
        }
        Op::AddGuide { guide, symmetry } => {
            let shape = guide.to_guide_shape()?;
            rebuild_after_guide_change(doc, ctx, |d| {
                if *symmetry {
                    d.guides.extend(symmetry_guide_shapes(&shape, d.symmetry));
                } else {
                    d.guides.push(shape);
                }
            });
            Ok(0)
        }
        Op::ClearGuides => {
            if !doc.guides.is_empty() {
                rebuild_after_guide_change(doc, ctx, |d| d.guides.clear());
            }
            Ok(0)
        }
        Op::GuidesOnly { value } => {
            if doc.guides_only != *value {
                rebuild_after_guide_change(doc, ctx, |d| d.guides_only = *value);
            }
            Ok(0)
        }
    }
}

fn apply_text(
    doc: &mut Document,
    ctx: &GridContext,
    color: &str,
    rows: &[String],
    legend: &BTreeMap<String, String>,
    region: [f64; 4],
) -> Result<usize, String> {
    if !region.iter().all(|v| v.is_finite()) {
        return Err("region には有限な数値を指定してください".into());
    }
    let grid: Vec<Vec<char>> = rows.iter().map(|r| r.chars().collect()).collect();
    let n_rows = grid.len();
    let n_cols = grid.iter().map(Vec::len).max().unwrap_or(0);
    if n_rows == 0 || n_cols == 0 {
        return Err("rows が空です".into());
    }
    let mut map: HashMap<char, Option<String>> = HashMap::new();
    let mut problems: Vec<String> = Vec::new();
    for (k, v) in legend {
        let mut chars = k.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else {
            problems.push(format!("legend のキー \"{k}\" は 1 文字にしてください"));
            continue;
        };
        let value = v.trim();
        if value.eq_ignore_ascii_case("erase") || value.is_empty() {
            map.insert(ch, None);
        } else if let Some(c) = normalize_color(value) {
            map.insert(ch, Some(c));
        } else {
            problems.push(format!("legend の色 \"{v}\" を読めません"));
        }
    }

    let [x0, y0, x1, y1] = region;
    let (w, h) = (x1 - x0, y1 - y0);
    let mut unknown: Vec<char> = Vec::new();
    let mut changed = 0usize;
    for (r, line) in grid.iter().enumerate() {
        for (c, ch) in line.iter().enumerate() {
            if matches!(ch, '.' | ' ' | '　') {
                continue;
            }
            let target = match map.get(ch) {
                Some(t) => t.clone(),
                None => {
                    if !unknown.contains(ch) {
                        unknown.push(*ch);
                    }
                    Some(color.to_string())
                }
            };
            let p = [
                x0 + (c as f64 + 0.5) / n_cols as f64 * w,
                y0 + (r as f64 + 0.5) / n_rows as f64 * h,
            ];
            for sp in symmetry_points(to_canvas(p), doc.symmetry) {
                if let Some(idx) = ctx.spatial.hit_test(sp, &ctx.cells) {
                    changed +=
                        write_cells(&mut doc.fills, &ctx.cells, &[idx], target.as_deref());
                }
            }
        }
    }
    if !unknown.is_empty() {
        let list: String = unknown.iter().collect();
        problems.push(format!(
            "legend にない文字 \"{list}\" は現在の色 {color} で塗りました"
        ));
    }
    if problems.is_empty() {
        Ok(changed)
    } else {
        Err(problems.join(" / "))
    }
}
