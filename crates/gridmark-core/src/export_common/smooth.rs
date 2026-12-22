//! ポリゴン結合・共線簡約・外殻スムージング（斜めつなぎ / Chaikin 曲線）。

use i_overlay::core::fill_rule::FillRule;
use i_overlay::float::simplify::SimplifyShape;

use crate::geometry::{Point, polygon_signed_area};
use crate::grids::Cell;

use super::inset_contour;
use super::options::{ExportOptions, MAX_GAP, SmoothMode, SmoothScope, clamp_finite};
use super::topology::{PinGrid, VertexColorCounts, is_vertex_pinned, point_on_segment};

/// 各辺の途中（端点以外）に乗っているピン留め対象頂点を挿入して辺を分割する。
/// これにより、T 字接合先の長い辺が隣色と共有する角で分割され、スムージング時の曲率・隙間が完全一致する。
fn split_contour_at_pins(contour: &[Point], pin_grid: &PinGrid) -> Vec<Point> {
    let n = contour.len();
    if n < 3 || pin_grid.is_empty() {
        return contour.to_vec();
    }
    let eps = pin_grid.eps;
    let bucket = pin_grid.bucket;
    let mut out: Vec<Point> = Vec::with_capacity(n);
    for i in 0..n {
        let a = contour[i];
        let b = contour[(i + 1) % n];
        out.push(a);

        let min_x = a[0].min(b[0]) - eps;
        let max_x = a[0].max(b[0]) + eps;
        let min_y = a[1].min(b[1]) - eps;
        let max_y = a[1].max(b[1]) + eps;
        let x0 = (min_x / bucket).floor() as i64;
        let x1 = (max_x / bucket).floor() as i64;
        let y0 = (min_y / bucket).floor() as i64;
        let y1 = (max_y / bucket).floor() as i64;

        let mut mids: Vec<(f64, Point)> = Vec::new();
        for by in y0..=y1 {
            for bx in x0..=x1 {
                let Some(cands) = pin_grid.cells.get(&(bx, by)) else {
                    continue;
                };
                for &q in cands {
                    if q[0] < min_x || q[0] > max_x || q[1] < min_y || q[1] > max_y {
                        continue;
                    }
                    let da = (q[0] - a[0]).hypot(q[1] - a[1]);
                    let db = (q[0] - b[0]).hypot(q[1] - b[1]);
                    if da > eps && db > eps && point_on_segment(q, a, b, eps) {
                        mids.push((da, q));
                    }
                }
            }
        }
        if !mids.is_empty() {
            mids.sort_by(|u, v| u.0.total_cmp(&v.0));
            for (_, q) in mids {
                if out
                    .last()
                    .is_none_or(|&prev| (q[0] - prev[0]).hypot(q[1] - prev[1]) > eps)
                {
                    out.push(q);
                }
            }
        }
    }
    out
}

/// 同一直線上にある冗長な中間頂点を除去する（`counts` 指定時はピン留め頂点を保護する）。
pub(crate) fn simplify_collinear_with_pins(
    contour: &[Point],
    counts: Option<(&VertexColorCounts, SmoothScope)>,
) -> Vec<Point> {
    let mut pts: Vec<Point> = Vec::with_capacity(contour.len());
    for &p in contour {
        if pts
            .last()
            .is_none_or(|&prev| (p[0] - prev[0]).hypot(p[1] - prev[1]) > 1e-6)
        {
            pts.push(p);
        }
    }
    while pts.len() >= 2 {
        let a = pts[0];
        let Some(&b) = pts.last() else {
            break;
        };
        if (a[0] - b[0]).hypot(a[1] - b[1]) <= 1e-6 {
            pts.pop();
        } else {
            break;
        }
    }
    if pts.len() < 3 {
        return pts;
    }

    let mut out = Vec::with_capacity(pts.len());
    let n = pts.len();
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let cur = pts[i];
        let next = pts[(i + 1) % n];
        if let Some((c, scope)) = counts
            && is_vertex_pinned(cur, c, scope)
        {
            out.push(cur);
            continue;
        }
        let u = [cur[0] - prev[0], cur[1] - prev[1]];
        let v = [next[0] - cur[0], next[1] - cur[1]];
        let lu = u[0].hypot(u[1]);
        let lv = v[0].hypot(v[1]);
        if lu < 1e-6 || lv < 1e-6 {
            continue;
        }
        let cross = (u[0] * v[1] - u[1] * v[0]) / (lu * lv);
        let dot = (u[0] * v[0] + u[1] * v[1]) / (lu * lv);
        // ほぼ一直線（角度差 < 約 0.3°）の中間頂点は省略
        if cross.abs() < 5e-3 && dot > 0.0 {
            continue;
        }
        out.push(cur);
    }
    if out.len() >= 3 { out } else { pts }
}

/// 同一直線上にある冗長な中間頂点を除去する（大半径フィレットが長い辺をまたげるようにするため）。
pub fn simplify_collinear(contour: &[Point]) -> Vec<Point> {
    simplify_collinear_with_pins(contour, None)
}

/// ポリゴン群を巻き順統一＋`i_overlay` ユニオン結合＋共線簡約する共通処理。
fn union_polygons_with_pins(
    polys: Vec<Vec<Point>>,
    pin_ctx: Option<(&VertexColorCounts, SmoothScope)>,
) -> Vec<Vec<Vec<Point>>> {
    let mut contours: Vec<Vec<Point>> = Vec::with_capacity(polys.len());
    for mut pts in polys {
        if pts.len() < 3 {
            continue;
        }
        // FillRule::NonZero で確実に和集合になるよう、巻き順を統一（正の符号付き面積）
        if polygon_signed_area(&pts) < 0.0 {
            pts.reverse();
        }
        contours.push(pts);
    }
    if contours.is_empty() {
        return Vec::new();
    }
    let mut shapes = contours.simplify_shape(FillRule::NonZero);
    for shape in &mut shapes {
        for contour in shape.iter_mut() {
            *contour = simplify_collinear_with_pins(contour, pin_ctx);
        }
        shape.retain(|c| c.len() >= 3);
    }
    shapes.retain(|s| !s.is_empty());
    shapes
}

/// 任意のポリゴン群を `i_overlay` でユニオン結合し、輪郭の集合（形状 -> 輪郭 -> 頂点列）を返す。
///
/// 同一直線上の冗長な頂点も除去して返す。
pub fn union_polygons(polys: Vec<Vec<Point>>) -> Vec<Vec<Vec<Point>>> {
    union_polygons_with_pins(polys, None)
}

/// 閉じた輪郭に外殻スムージング（斜めつなぎ / 曲線スムージング）を適用する。
pub fn smooth_contour(
    contour: &[Point],
    mode: SmoothMode,
    scope: SmoothScope,
    strength: f64,
    cell_size: f64,
    counts: &VertexColorCounts,
) -> Vec<Point> {
    let strength = clamp_finite(strength, 0.0, 1.0, 0.0);
    if mode == SmoothMode::Off || strength <= 1e-4 || contour.len() < 3 {
        return contour.to_vec();
    }

    match mode {
        SmoothMode::Off => contour.to_vec(),
        SmoothMode::Diagonal => {
            // 階段状の短い凹凸（1〜2マス程度）を検出し、斜め線で繋ぐ（長い直線・直角は残す）
            let n = contour.len();
            let mut edge_len = vec![0.0f64; n];
            for i in 0..n {
                let a = contour[i];
                let b = contour[(i + 1) % n];
                edge_len[i] = (b[0] - a[0]).hypot(b[1] - a[1]);
            }
            let max_step = cell_size * (1.15 + strength * 1.35);
            let mut desired_d = vec![0.0f64; n];
            let mut dir_prevs = vec![[0.0, 0.0]; n];
            let mut dir_nexts = vec![[0.0, 0.0]; n];

            for i in 0..n {
                let prev = contour[(i + n - 1) % n];
                let cur = contour[i];
                let next = contour[(i + 1) % n];
                if is_vertex_pinned(cur, counts, scope) {
                    continue;
                }
                let lp = edge_len[(i + n - 1) % n];
                let ln = edge_len[i];
                if lp < 1e-6 || ln < 1e-6 {
                    continue;
                }
                // 両辺とも短い階段・ドット角であるときだけ斜めカット対象にする
                if lp > max_step || ln > max_step {
                    continue;
                }
                let dp = [(prev[0] - cur[0]) / lp, (prev[1] - cur[1]) / lp];
                let dn = [(next[0] - cur[0]) / ln, (next[1] - cur[1]) / ln];
                let dot = (dp[0] * dn[0] + dp[1] * dn[1]).clamp(-1.0, 1.0);
                let theta = dot.acos();
                // 直角付近（50°〜135°）の階段角のみ対象
                if !(0.85..=2.36).contains(&theta) {
                    continue;
                }
                dir_prevs[i] = dp;
                dir_nexts[i] = dn;
                desired_d[i] = lp.min(ln) * 0.5 * strength.clamp(0.15, 1.0);
            }

            // 隣接頂点のカット距離の合計が辺長を超えないようクランプ
            let mut actual_d = desired_d.clone();
            for i in 0..n {
                let j = (i + 1) % n;
                let sum = desired_d[i] + desired_d[j];
                if sum > edge_len[i] && sum > 1e-9 {
                    let s = edge_len[i] / sum;
                    actual_d[i] = actual_d[i].min(desired_d[i] * s);
                    actual_d[j] = actual_d[j].min(desired_d[j] * s);
                }
            }

            let mut out = Vec::with_capacity(n * 2);
            for i in 0..n {
                let cur = contour[i];
                let d = actual_d[i];
                if d <= 1e-6 {
                    out.push(cur);
                } else {
                    let dp = dir_prevs[i];
                    let dn = dir_nexts[i];
                    out.push([cur[0] + dp[0] * d, cur[1] + dp[1] * d]);
                    out.push([cur[0] + dn[0] * d, cur[1] + dn[1] * d]);
                }
            }
            simplify_collinear_with_pins(&out, Some((counts, scope)))
        }
        SmoothMode::Curve => {
            // セルサイズ基準の上限付き Chaikin コーナーカッティング
            let iters: usize = if strength <= 0.34 {
                1
            } else if strength <= 0.67 {
                2
            } else {
                3
            };
            let t = 0.14 + 0.11 * strength;
            let base_cut = (cell_size * t * 1.5).max(1e-6);
            let mut cur_pts = contour.to_vec();
            let mut pinned: Vec<bool> = cur_pts
                .iter()
                .map(|&p| is_vertex_pinned(p, counts, scope))
                .collect();

            for iter in 0..iters {
                let n = cur_pts.len();
                if n < 3 {
                    break;
                }
                let max_cut = base_cut * 0.5_f64.powi(iter as i32);
                let mut next_pts = Vec::with_capacity(n * 2);
                let mut next_pinned = Vec::with_capacity(n * 2);
                for i in 0..n {
                    let a = cur_pts[i];
                    let b = cur_pts[(i + 1) % n];
                    let pa = pinned[i];
                    let pb = pinned[(i + 1) % n];
                    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
                    let t_eff = if len > 1e-9 {
                        t.min(max_cut / len)
                    } else {
                        t
                    };
                    if pa {
                        next_pts.push(a);
                        next_pinned.push(true);
                    } else {
                        next_pts.push([
                            a[0] + (b[0] - a[0]) * t_eff,
                            a[1] + (b[1] - a[1]) * t_eff,
                        ]);
                        next_pinned.push(false);
                    }
                    if !pb {
                        next_pts.push([
                            b[0] + (a[0] - b[0]) * t_eff,
                            b[1] + (a[1] - b[1]) * t_eff,
                        ]);
                        next_pinned.push(false);
                    }
                }
                if next_pts.len() < 3 {
                    break;
                }
                cur_pts = next_pts;
                pinned = next_pinned;
            }
            simplify_collinear_with_pins(&cur_pts, Some((counts, scope)))
        }
    }
}

/// 事前構築済みの `PinGrid` を使って同色セル結合・スムージング・`gap` を適用する内部実装。
pub(crate) fn merged_shapes_for_export_with_pins(
    group_cells: &[&Cell],
    options: &ExportOptions,
    cell_size: f64,
    counts: &VertexColorCounts,
    pin_grid: Option<&PinGrid>,
) -> Vec<Vec<Vec<Point>>> {
    let polys: Vec<Vec<Point>> = group_cells.iter().map(|c| c.points.clone()).collect();
    let pin_ctx = options
        .smoothing_active()
        .then_some((counts, options.smooth_scope));
    let mut shapes = union_polygons_with_pins(polys, pin_ctx);
    if shapes.is_empty() {
        return shapes;
    }

    // 1. 外殻スムージング（斜めつなぎ / 曲線）
    if options.smoothing_active() {
        for shape in &mut shapes {
            for contour in shape.iter_mut() {
                if let Some(pg) = pin_grid
                    && !pg.is_empty()
                {
                    *contour = split_contour_at_pins(contour, pg);
                }
                let next = smooth_contour(
                    contour,
                    options.smooth_mode,
                    options.smooth_scope,
                    options.smooth_strength,
                    cell_size,
                    counts,
                );
                if next.len() >= 3 {
                    *contour = next;
                }
            }
        }
    }

    // 2. 結合後の隙間オフセット
    let gap = clamp_finite(options.gap, 0.0, MAX_GAP, 0.0);
    if gap > 0.0 {
        let inset = gap * cell_size * 0.5;
        for shape in &mut shapes {
            for contour in shape.iter_mut() {
                let before_sign = polygon_signed_area(contour).signum();
                let next = inset_contour(contour, inset);
                if polygon_signed_area(&next).signum() == before_sign && next.len() >= 3 {
                    *contour = next;
                }
            }
        }
    }
    shapes
}

/// 同色セル結合・外殻スムージング・`gap` 内側オフセットを一括適用した輪郭群を返す。
pub fn merged_shapes_for_export(
    group_cells: &[&Cell],
    options: &ExportOptions,
    cell_size: f64,
    counts: &VertexColorCounts,
) -> Vec<Vec<Vec<Point>>> {
    let pin_grid = options
        .smoothing_active()
        .then(|| PinGrid::build(counts, options.smooth_scope, cell_size));
    merged_shapes_for_export_with_pins(
        group_cells,
        options,
        cell_size,
        counts,
        pin_grid.as_ref(),
    )
}

/// 同色セル結合後に `gap` による内側オフセットを適用した輪郭群を返す（後方互換）。
pub fn merged_shapes_with_gap(
    group_cells: &[&Cell],
    gap: f64,
    cell_size: f64,
) -> Vec<Vec<Vec<Point>>> {
    let opts = ExportOptions {
        gap,
        ..ExportOptions::default()
    };
    merged_shapes_for_export(group_cells, &opts, cell_size, &VertexColorCounts::new())
}
