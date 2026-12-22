//! フィレット（真円弧）・面取り（チャンファー）パス生成と、GUI 用の編集可能角収集。

use std::collections::HashMap;

use crate::document::Document;
use crate::geometry::Point;
use crate::grids::Cell;

use super::options::{
    CornerOverride, CornerStyle, CornerTarget, ExportOptions, MAX_CORNER, clamp_finite,
};
use super::smooth::merged_shapes_for_export_with_pins;
use super::topology::{PinGrid, VertexColorCounts, build_vertex_color_counts};
use super::{cell_shape, group_cells_by_color, typical_cell_size};

/// 書き出し用のパス命令。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCmd {
    MoveTo(Point),
    LineTo(Point),
    /// 2 次ベジェ曲線（制御点, 終点）。
    QuadTo(Point, Point),
    /// 3 次ベジェ曲線（制御点1, 制御点2, 終点）。真円フィレットに使用。
    CubicTo(Point, Point, Point),
    Close,
}

/// 個別頂点オーバーライドのヒット判定距離。
pub fn corner_override_tolerance(cell_size: f64) -> f64 {
    (cell_size * 0.25).clamp(2.0, 24.0)
}

/// 指定座標に最も近い個別オーバーライドを返す。
pub fn find_corner_override(
    overrides: &[CornerOverride],
    pt: Point,
    cell_size: f64,
) -> Option<&CornerOverride> {
    if overrides.is_empty() {
        return None;
    }
    let tol = corner_override_tolerance(cell_size);
    let tol_sq = tol * tol;
    overrides
        .iter()
        .filter_map(|ov| {
            let d2 = (ov.x - pt[0]).powi(2) + (ov.y - pt[1]).powi(2);
            (d2 <= tol_sq).then_some((ov, d2))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(ov, _)| ov)
}

/// 閉じた輪郭を、指定の半径・形状・対象・個別オーバーライドに従ってフィレット／面取りしたパス命令列へ変換する。
///
/// 隣接する2頂点の接線距離の合計が辺の長さを超える場合は比率で自動縮小するため、
/// 大きな半径を指定しても輪郭が自己交差して破綻しない。
pub fn contour_path_styled(
    contour: &[Point],
    default_radius: f64,
    default_style: CornerStyle,
    target: CornerTarget,
    cell_size: f64,
    overrides: &[CornerOverride],
) -> Vec<PathCmd> {
    let n = contour.len();
    if n < 3 {
        return Vec::new();
    }
    let default_radius = if default_radius.is_finite() {
        default_radius.max(0.0)
    } else {
        0.0
    };
    let has_any = default_radius > 0.0 || !overrides.is_empty();
    if !has_any {
        let mut cmds = Vec::with_capacity(n + 1);
        cmds.push(PathCmd::MoveTo(contour[0]));
        cmds.extend(contour[1..].iter().map(|&p| PathCmd::LineTo(p)));
        cmds.push(PathCmd::Close);
        return cmds;
    }

    // 各辺の長さ（edge_len[i] = dist(contour[i], contour[i+1])）
    let mut edge_len = vec![0.0f64; n];
    for i in 0..n {
        let a = contour[i];
        let b = contour[(i + 1) % n];
        edge_len[i] = (b[0] - a[0]).hypot(b[1] - a[1]);
    }

    // パス 1: 各頂点の希望接線距離 d、有効ななす角 theta、スタイルを決定
    let mut desired_d = vec![0.0f64; n];
    let mut half_tan = vec![1.0f64; n];
    let mut corner_theta = vec![std::f64::consts::PI; n];
    let mut styles = vec![default_style; n];
    let mut dir_prevs = vec![[0.0, 0.0]; n];
    let mut dir_nexts = vec![[0.0, 0.0]; n];

    for i in 0..n {
        let prev = contour[(i + n - 1) % n];
        let cur = contour[i];
        let next = contour[(i + 1) % n];
        let lp = edge_len[(i + n - 1) % n];
        let ln = edge_len[i];
        if lp < 1e-9 || ln < 1e-9 {
            continue;
        }
        let u = [cur[0] - prev[0], cur[1] - prev[1]];
        let v = [next[0] - cur[0], next[1] - cur[1]];
        let cross = u[0] * v[1] - u[1] * v[0];

        let dp = [(prev[0] - cur[0]) / lp, (prev[1] - cur[1]) / lp];
        let dn = [(next[0] - cur[0]) / ln, (next[1] - cur[1]) / ln];
        dir_prevs[i] = dp;
        dir_nexts[i] = dn;

        let dot = (dp[0] * dn[0] + dp[1] * dn[1]).clamp(-1.0, 1.0);
        let theta = dot.acos();
        // ほぼ直線（178°以上）または折り返し（2°以下）は加工しない
        if theta > std::f64::consts::PI - 0.035 || theta < 0.035 {
            continue;
        }

        let (r, style) = if let Some(ov) = find_corner_override(overrides, cur, cell_size) {
            (
                clamp_finite(ov.radius, 0.0, MAX_CORNER, 0.0) * cell_size,
                ov.style.unwrap_or(default_style),
            )
        } else {
            let is_outer = cross > 0.0;
            let matches_target = match target {
                CornerTarget::Both => true,
                CornerTarget::Outer => is_outer,
                CornerTarget::Inner => !is_outer,
            };
            if !matches_target || default_radius <= 0.0 {
                continue;
            }
            (default_radius, default_style)
        };

        if r <= 1e-6 {
            continue;
        }
        let t = (theta * 0.5).tan();
        if t < 1e-6 {
            continue;
        }
        desired_d[i] = r / t;
        half_tan[i] = t;
        corner_theta[i] = theta;
        styles[i] = style;
    }

    // パス 2: 隣接する2頂点が同じ辺上で重ならないよう各辺ごとに接線距離をクランプ
    let mut actual_d = desired_d.clone();
    for i in 0..n {
        let j = (i + 1) % n;
        let sum = desired_d[i] + desired_d[j];
        let max_len = edge_len[i];
        if sum > max_len && sum > 1e-9 {
            let scale = max_len / sum;
            actual_d[i] = actual_d[i].min(desired_d[i] * scale);
            actual_d[j] = actual_d[j].min(desired_d[j] * scale);
        }
    }

    // パス 3: パス命令列の組み立て
    let mut cmds = Vec::with_capacity(n * 2 + 2);
    for i in 0..n {
        let cur = contour[i];
        let d = actual_d[i];
        if d <= 1e-6 {
            if i == 0 {
                cmds.push(PathCmd::MoveTo(cur));
            } else {
                cmds.push(PathCmd::LineTo(cur));
            }
            continue;
        }
        let dp = dir_prevs[i];
        let dn = dir_nexts[i];
        let a = [cur[0] + dp[0] * d, cur[1] + dp[1] * d];
        let b = [cur[0] + dn[0] * d, cur[1] + dn[1] * d];

        if i == 0 {
            cmds.push(PathCmd::MoveTo(a));
        } else {
            cmds.push(PathCmd::LineTo(a));
        }

        match styles[i] {
            CornerStyle::Chamfer => {
                cmds.push(PathCmd::LineTo(b));
            }
            CornerStyle::Round => {
                // 真円アークの 3 次ベジェ近似: h = r_eff * (4/3) * tan(alpha / 4)
                let alpha = std::f64::consts::PI - corner_theta[i];
                let r_eff = d * half_tan[i];
                let h = (r_eff * (4.0 / 3.0) * (alpha * 0.25).tan()).min(d);
                let c1 = [a[0] - dp[0] * h, a[1] - dp[1] * h];
                let c2 = [b[0] - dn[0] * h, b[1] - dn[1] * h];
                cmds.push(PathCmd::CubicTo(c1, c2, b));
            }
        }
    }
    cmds.push(PathCmd::Close);
    cmds
}

/// 閉じた輪郭を、各頂点で半径 `radius` の角丸にしたパス命令列へ変換する（従来 API 互換）。
pub fn contour_path(contour: &[Point], radius: f64) -> Vec<PathCmd> {
    contour_path_styled(
        contour,
        radius,
        CornerStyle::Round,
        CornerTarget::Both,
        1.0,
        &[],
    )
}

/// フィレットツールでキャンバス上に表示・編集する角（頂点）の情報。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilletCorner {
    pub point: Point,
    pub is_outer: bool,
    /// 現在適用されている半径倍率（セル一辺に対する倍率）。
    pub effective_radius: f64,
    /// 個別オーバーライドが設定されているか。
    pub has_override: bool,
    pub style: CornerStyle,
}

/// 現在の文書の結合輪郭から、フィレット対象となる角の一覧を収集する。
///
/// 空間ハッシュにより重複頂点排除を O(V) で行う。
pub fn collect_fillet_corners(
    doc: &Document,
    cells: &[Cell],
    options: &ExportOptions,
) -> Vec<FilletCorner> {
    let fills = doc.visible_fills();
    let cell_size = typical_cell_size(cells);
    let need_smooth = options.merge_same_color && options.smoothing_active();
    let counts = if need_smooth {
        build_vertex_color_counts(fills.as_ref(), cells)
    } else {
        VertexColorCounts::new()
    };
    let pin_grid = need_smooth.then(|| PinGrid::build(&counts, options.smooth_scope, cell_size));
    let grouped = group_cells_by_color(fills.as_ref(), cells);

    let mut out: Vec<FilletCorner> = Vec::new();
    let mut seen_grid: HashMap<(i64, i64), Vec<Point>> = HashMap::new();
    let default_corner = clamp_finite(options.corner, 0.0, MAX_CORNER, 0.0);

    for (_hex, group_cells) in grouped {
        let shapes = if options.merge_same_color {
            merged_shapes_for_export_with_pins(
                &group_cells,
                options,
                cell_size,
                &counts,
                pin_grid.as_ref(),
            )
        } else {
            let polys: Vec<Vec<Point>> = group_cells
                .iter()
                .map(|c| cell_shape(&c.points, options.gap))
                .collect();
            vec![polys]
        };
        for shape in shapes {
            for contour in shape {
                let n = contour.len();
                if n < 3 {
                    continue;
                }
                for i in 0..n {
                    let prev = contour[(i + n - 1) % n];
                    let cur = contour[i];
                    let next = contour[(i + 1) % n];
                    let lp = (prev[0] - cur[0]).hypot(prev[1] - cur[1]);
                    let ln = (next[0] - cur[0]).hypot(next[1] - cur[1]);
                    if lp < 1e-9 || ln < 1e-9 {
                        continue;
                    }
                    let u = [cur[0] - prev[0], cur[1] - prev[1]];
                    let v = [next[0] - cur[0], next[1] - cur[1]];
                    let cross = u[0] * v[1] - u[1] * v[0];
                    let is_outer = cross > 0.0;

                    let ov = find_corner_override(&doc.corner_overrides, cur, cell_size);
                    if ov.is_none() {
                        let dp = [(prev[0] - cur[0]) / lp, (prev[1] - cur[1]) / lp];
                        let dn = [(next[0] - cur[0]) / ln, (next[1] - cur[1]) / ln];
                        let dot = (dp[0] * dn[0] + dp[1] * dn[1]).clamp(-1.0, 1.0);
                        let theta = dot.acos();
                        // 緩やかな曲線上の折れ点（約 165°以上）や折り返し（約 2°以下）はハンドル対象外にする
                        if !(0.035..=2.88).contains(&theta) {
                            continue;
                        }
                    }

                    // 空間ハッシュ（1.0 単位バケット、近傍 3x3 探索）で O(1) 重複排除
                    let bx = cur[0].floor() as i64;
                    let by = cur[1].floor() as i64;
                    let mut dup = false;
                    'check: for dy in -1..=1 {
                        for dx in -1..=1 {
                            if let Some(pts) = seen_grid.get(&(bx + dx, by + dy)) {
                                for &p in pts {
                                    if (p[0] - cur[0]).hypot(p[1] - cur[1]) < 1.0 {
                                        dup = true;
                                        break 'check;
                                    }
                                }
                            }
                        }
                    }
                    if dup {
                        continue;
                    }
                    seen_grid.entry((bx, by)).or_default().push(cur);

                    let (effective_radius, style, has_override) = if let Some(ov) = ov {
                        (
                            clamp_finite(ov.radius, 0.0, MAX_CORNER, 0.0),
                            ov.style.unwrap_or(options.corner_style),
                            true,
                        )
                    } else {
                        let active = match options.corner_target {
                            CornerTarget::Both => true,
                            CornerTarget::Outer => is_outer,
                            CornerTarget::Inner => !is_outer,
                        };
                        (
                            if active { default_corner } else { 0.0 },
                            options.corner_style,
                            false,
                        )
                    };
                    out.push(FilletCorner {
                        point: cur,
                        is_outer,
                        effective_radius,
                        has_override,
                        style,
                    });
                }
            }
        }
    }
    out
}
