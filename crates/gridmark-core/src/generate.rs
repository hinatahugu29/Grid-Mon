//! 現在のグリッド・対称・パレットからランダムな幾何学マークを生成するアイデア出し機能。

use crate::document::{Fills, Symmetry, symmetry_points};
use crate::geometry::{SpatialIndex, polygon_centroid};
use crate::grids::Cell;
use crate::{CANVAS_CENTER, DRAW_SIZE};

/// ランダム生成オプション。
#[derive(Debug, Clone)]
pub struct GenerateOptions {
    /// 決定論的シード値。
    pub seed: u64,
    /// 使用候補の色（`#rrggbb`）。ここから 1〜3 色を選んで塗る。
    pub colors: Vec<String>,
    /// 塗り密度の目安（0.1〜0.7）。
    pub fill_ratio: f64,
}

impl Default for GenerateOptions {
    fn default() -> Self {
        Self {
            seed: 1,
            colors: vec![
                "#2dd4bf".to_string(),
                "#38bdf8".to_string(),
                "#6366f1".to_string(),
            ],
            fill_ratio: 0.35,
        }
    }
}

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        // 0 だと xorshift が進まないため非ゼロ化
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xA076_1D64_78BD_642F | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            0
        } else {
            (self.next_u64() as usize) % bound
        }
    }

    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

/// ランダムな幾何学マークを 1 案生成し、`Fills` を返す。
///
/// 中心付近から隣接セルをたどる連結ストロークを対称モードに従って塗ることで、
/// ロゴマークらしいまとまりのあるシルエットを生成する。
pub fn generate_random_mark(
    cells: &[Cell],
    spatial: &SpatialIndex,
    adjacency: &[Vec<usize>],
    symmetry: Symmetry,
    options: &GenerateOptions,
) -> Fills {
    let mut fills = Fills::new();
    if cells.is_empty() || options.colors.is_empty() {
        return fills;
    }

    let mut rng = Rng::new(options.seed);

    // 1〜3 色のサブパレットを選ぶ
    let max_pick = options.colors.len().min(3);
    let color_count = if max_pick == 1 {
        1
    } else {
        1 + rng.next_usize(max_pick)
    };
    let mut picked_colors: Vec<&str> = Vec::with_capacity(color_count);
    for _ in 0..color_count {
        let c = options.colors[rng.next_usize(options.colors.len())].as_str();
        if !picked_colors.contains(&c) {
            picked_colors.push(c);
        }
    }
    if picked_colors.is_empty() {
        picked_colors.push(options.colors[0].as_str());
    }

    // 中心から一定半径内にある候補セル（外周に張り付きすぎないロゴバランス）
    let max_r = DRAW_SIZE * (0.34 + rng.next_f64() * 0.14);
    let inner_cells: Vec<usize> = cells
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            let p = polygon_centroid(&c.points);
            let dx = p[0] - CANVAS_CENTER;
            let dy = p[1] - CANVAS_CENTER;
            (dx * dx + dy * dy).sqrt() <= max_r
        })
        .map(|(i, _)| i)
        .collect();

    if inner_cells.is_empty() {
        return fills;
    }

    let target_filled = ((inner_cells.len() as f64) * options.fill_ratio.clamp(0.1, 0.7))
        .round()
        .max(2.0) as usize;

    // 対称モードをそのまま使う（対称なしの場合は左右対称か4回回転を弱めに補助せず指定通り）
    let sym = symmetry;
    let stroke_count = 2 + rng.next_usize(3);
    let mut current = inner_cells[rng.next_usize(inner_cells.len())];

    let mut steps = 0usize;
    let max_steps = target_filled.saturating_mul(6).clamp(16, 4000);

    for s in 0..stroke_count {
        let color = picked_colors[s % picked_colors.len()];
        // 2 ストローク目以降は既存の塗りセルの近傍から伸ばすとまとまりやすい
        if s > 0 && !fills.is_empty() && rng.next_f64() < 0.7 {
            current = inner_cells[rng.next_usize(inner_cells.len())];
        }

        let stroke_budget = (target_filled / stroke_count).max(1);
        let mut painted_in_stroke = 0usize;
        while painted_in_stroke < stroke_budget && fills.len() < target_filled && steps < max_steps
        {
            steps += 1;
            let center = polygon_centroid(&cells[current].points);
            for sp in symmetry_points(center, sym) {
                if let Some(idx) = spatial.hit_test(sp, cells)
                    && fills.insert(cells[idx].id.clone(), color.to_string()).is_none()
                {
                    painted_in_stroke += 1;
                }
            }

            // 隣接セルへ移動（なるべく inner_cells 圏内に留まる）
            let neighbors = &adjacency[current];
            if neighbors.is_empty() || rng.next_f64() < 0.08 {
                current = inner_cells[rng.next_usize(inner_cells.len())];
            } else {
                let mut next = neighbors[rng.next_usize(neighbors.len())];
                let p = polygon_centroid(&cells[next].points);
                let dist = ((p[0] - CANVAS_CENTER).powi(2) + (p[1] - CANVAS_CENTER).powi(2)).sqrt();
                if dist > max_r {
                    // 中心寄りに引き戻す
                    if let Some(&closer) = neighbors.iter().min_by(|&&a, &&b| {
                        let pa = polygon_centroid(&cells[a].points);
                        let pb = polygon_centroid(&cells[b].points);
                        let da = (pa[0] - CANVAS_CENTER).powi(2) + (pa[1] - CANVAS_CENTER).powi(2);
                        let db = (pb[0] - CANVAS_CENTER).powi(2) + (pb[1] - CANVAS_CENTER).powi(2);
                        da.total_cmp(&db)
                    }) {
                        next = closer;
                    }
                }
                current = next;
            }
        }
    }

    fills
}
