//! 塗り済みセルの頂点トポロジ解析（色境界・T 字接合・サドル点検出とピン留め空間グリッド）。

use std::collections::HashMap;

use crate::document::Fills;
use crate::geometry::Point;
use crate::grids::Cell;

use super::options::SmoothScope;
use super::typical_cell_size;

/// 頂点座標を量子化したキー（共有頂点・色境界の判定に使用）。
pub type VertexKey = (i64, i64);

/// 各頂点に接している色の数（1 = 外殻のみ、2 = 2色の境界、3以上 = T字/X字交差点）。
pub type VertexColorCounts = HashMap<VertexKey, usize>;

/// ピン留め対象頂点の空間ハッシュ（色グループ間で共有して再利用する）。
pub(crate) struct PinGrid {
    pub bucket: f64,
    pub eps: f64,
    pub cells: HashMap<(i64, i64), Vec<Point>>,
}

impl PinGrid {
    pub fn build(counts: &VertexColorCounts, scope: SmoothScope, cell_size: f64) -> Self {
        let bucket = cell_size.max(1.0);
        let eps = (cell_size * 0.02).clamp(0.01, 0.08);
        let mut cells: HashMap<(i64, i64), Vec<Point>> = HashMap::new();
        for (&(kx, ky), &n) in counts {
            if is_count_pinned(n, scope) {
                let p = [kx as f64 / 100.0, ky as f64 / 100.0];
                let bx = (p[0] / bucket).floor() as i64;
                let by = (p[1] / bucket).floor() as i64;
                cells.entry((bx, by)).or_default().push(p);
            }
        }
        Self { bucket, eps, cells }
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
}

pub(crate) fn vertex_key(p: Point) -> VertexKey {
    ((p[0] * 100.0).round() as i64, (p[1] * 100.0).round() as i64)
}

/// 点 `q` から線分 `a`–`b` までの距離が `eps` 以下か判定する。
pub(crate) fn point_on_segment(q: Point, a: Point, b: Point, eps: f64) -> bool {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    if len_sq < 1e-12 {
        return (q[0] - a[0]).hypot(q[1] - a[1]) <= eps;
    }
    let t = ((q[0] - a[0]) * abx + (q[1] - a[1]) * aby) / len_sq;
    if !(-1e-6..=1.0 + 1e-6).contains(&t) {
        return false;
    }
    let tc = t.clamp(0.0, 1.0);
    let px = a[0] + abx * tc;
    let py = a[1] + aby * tc;
    (q[0] - px).hypot(q[1] - py) <= eps
}

fn toggle_ray(rays: &mut Vec<[f64; 2]>, dir: [f64; 2]) {
    if let Some(pos) = rays
        .iter()
        .position(|r| r[0] * dir[0] + r[1] * dir[1] > 0.999)
    {
        rays.swap_remove(pos);
    } else {
        rays.push(dir);
    }
}

fn unit_dir(from: Point, to: Point) -> Option<[f64; 2]> {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let len = dx.hypot(dy);
    (len > 1e-9).then(|| [dx / len, dy / len])
}

#[derive(Default)]
struct VertexTopology {
    color_rays: HashMap<String, Vec<[f64; 2]>>,
    all_rays: Vec<[f64; 2]>,
}

impl VertexTopology {
    fn add_cell_rays(&mut self, color: &str, r1: Option<[f64; 2]>, r2: Option<[f64; 2]>) {
        let entry = self
            .color_rays
            .entry(color.to_string())
            .or_default();
        if let Some(d) = r1 {
            toggle_ray(entry, d);
            toggle_ray(&mut self.all_rays, d);
        }
        if let Some(d) = r2 {
            toggle_ray(entry, d);
            toggle_ray(&mut self.all_rays, d);
        }
    }
}

/// 塗り済みセル群から、各頂点に接している色の実効数を集計する。
///
/// T 字接合（辺の途中に乗る頂点）のレイ相殺（mod 2 境界）も行い、
/// `num_colors == 2` の場合でも「未塗り背景／外枠に接する 3 領域 T 字点」や
/// 「同色が対角に分かれた 4 領域 X 字サドル点（市松模様）」は `3`（分岐点）として返す。
pub fn build_vertex_color_counts(fills: &Fills, cells: &[Cell]) -> VertexColorCounts {
    let mut topo_map: HashMap<VertexKey, VertexTopology> = HashMap::new();
    let mut unique_pts: HashMap<VertexKey, Point> = HashMap::new();
    let mut painted: Vec<(&Cell, String)> = Vec::new();

    for cell in cells {
        let Some(hex) = fills.get(&cell.id) else {
            continue;
        };
        let pts = &cell.points;
        let m = pts.len();
        if m < 3 {
            continue;
        }
        let color = hex.to_ascii_lowercase();
        for i in 0..m {
            let cur = pts[i];
            let prev = pts[(i + m - 1) % m];
            let next = pts[(i + 1) % m];
            let vk = vertex_key(cur);
            topo_map.entry(vk).or_default().add_cell_rays(
                &color,
                unit_dir(cur, prev),
                unit_dir(cur, next),
            );
            unique_pts.entry(vk).or_insert(cur);
        }
        painted.push((cell, color));
    }

    // パス 2: brick や任意ガイド等の T 字接合（辺の途中に乗る頂点）をレイ相殺して反映する。
    if !painted.is_empty() && !unique_pts.is_empty() {
        let cell_size = typical_cell_size(cells);
        let bucket = cell_size.max(1.0);
        let eps = (cell_size * 0.015).clamp(0.01, 0.05);
        let mut grid: HashMap<(i64, i64), Vec<(VertexKey, Point)>> = HashMap::new();
        for (vk, p) in unique_pts {
            let bx = (p[0] / bucket).floor() as i64;
            let by = (p[1] / bucket).floor() as i64;
            grid.entry((bx, by)).or_default().push((vk, p));
        }

        for (cell, color) in &painted {
            let pts = &cell.points;
            let m = pts.len();
            let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
            let (mut max_x, mut max_y) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
            for &p in pts {
                min_x = min_x.min(p[0]);
                min_y = min_y.min(p[1]);
                max_x = max_x.max(p[0]);
                max_y = max_y.max(p[1]);
            }
            let x0 = ((min_x - eps) / bucket).floor() as i64;
            let x1 = ((max_x + eps) / bucket).floor() as i64;
            let y0 = ((min_y - eps) / bucket).floor() as i64;
            let y1 = ((max_y + eps) / bucket).floor() as i64;

            for by in y0..=y1 {
                for bx in x0..=x1 {
                    let Some(cands) = grid.get(&(bx, by)) else {
                        continue;
                    };
                    for &(vk, q) in cands {
                        if q[0] < min_x - eps
                            || q[0] > max_x + eps
                            || q[1] < min_y - eps
                            || q[1] > max_y + eps
                        {
                            continue;
                        }
                        if pts.iter().any(|&p| vertex_key(p) == vk) {
                            continue;
                        }
                        for i in 0..m {
                            let a = pts[i];
                            let b = pts[(i + 1) % m];
                            let da = (q[0] - a[0]).hypot(q[1] - a[1]);
                            let db = (q[0] - b[0]).hypot(q[1] - b[1]);
                            if da > eps && db > eps && point_on_segment(q, a, b, eps) {
                                topo_map.entry(vk).or_default().add_cell_rays(
                                    color,
                                    unit_dir(q, a),
                                    unit_dir(q, b),
                                );
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    topo_map
        .into_iter()
        .map(|(k, topo)| {
            let num_colors = topo.color_rays.len();
            let effective = if num_colors <= 1 {
                1
            } else if num_colors >= 3 {
                num_colors
            } else {
                let touches_bg = !topo.all_rays.is_empty();
                let is_saddle = topo.color_rays.values().any(|rays| rays.len() > 2);
                if touches_bg || is_saddle { 3 } else { 2 }
            };
            (k, effective)
        })
        .collect()
}

pub(crate) fn is_count_pinned(n: usize, scope: SmoothScope) -> bool {
    match scope {
        SmoothScope::Outer => n >= 2,
        SmoothScope::All => n >= 3,
    }
}

pub(crate) fn is_vertex_pinned(p: Point, counts: &VertexColorCounts, scope: SmoothScope) -> bool {
    let n = counts.get(&vertex_key(p)).copied().unwrap_or(1);
    is_count_pinned(n, scope)
}
