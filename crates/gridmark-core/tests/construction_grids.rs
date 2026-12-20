//! 追加したグリッド（レンガ・八角形・カゴメ・作図線グリッド）の検証。

use std::collections::{HashSet, VecDeque};
use std::time::Instant;

use gridmark_core::DRAW_SIZE;
use gridmark_core::geometry::{build_adjacency, polygon_area, polygon_signed_area};
use gridmark_core::grids::{GridParams, GridType, generate_cells};

const NEW_TYPES: [GridType; 9] = [
    GridType::Brick,
    GridType::Octagon,
    GridType::Trihex,
    GridType::Sunburst,
    GridType::Nested,
    GridType::Overlap,
    GridType::Flower,
    GridType::Rosette,
    GridType::Rings,
];

/// 隣接グラフで、最初のセルから全セルへたどり着けるか（バケツ塗りが途切れないか）。
fn connected_count(adj: &[Vec<usize>]) -> usize {
    let mut seen = vec![false; adj.len()];
    let mut queue = VecDeque::from([0]);
    seen[0] = true;
    let mut count = 1;
    while let Some(u) = queue.pop_front() {
        for &v in &adj[u] {
            if !seen[v] {
                seen[v] = true;
                count += 1;
                queue.push_back(v);
            }
        }
    }
    count
}

#[test]
fn new_grids_cover_draw_area_without_gaps() {
    for gt in NEW_TYPES {
        for density in [GridParams::MIN_DENSITY, 8, gt.max_density()] {
            let params = GridParams {
                grid_type: gt,
                density,
            };
            let start = Instant::now();
            let cells = generate_cells(&params);
            let elapsed = start.elapsed();
            assert!(!cells.is_empty(), "{gt:?} {density}: セルがある");

            let ids: HashSet<&str> = cells.iter().map(|c| c.id.as_str()).collect();
            assert_eq!(ids.len(), cells.len(), "{gt:?} {density}: ID が一意");
            let prefix = format!("{}-", gt.id_prefix());
            assert!(cells.iter().all(|c| c.id.starts_with(&prefix)));
            assert!(
                cells.iter().all(|c| polygon_signed_area(&c.points) > 0.0),
                "{gt:?} {density}: 向きがそろっている"
            );

            let total: f64 = cells.iter().map(|c| polygon_area(&c.points)).sum();
            let expected = DRAW_SIZE * DRAW_SIZE;
            assert!(
                (total - expected).abs() / expected < 1e-3,
                "{gt:?} {density}: 面積合計 {total} が描画領域 {expected} と一致"
            );

            let adj = build_adjacency(&cells);
            let reached = connected_count(&adj);
            assert_eq!(
                reached,
                cells.len(),
                "{gt:?} {density}: 隣接がつながっている（{reached}/{}）",
                cells.len()
            );
            println!(
                "{gt:?} density={density}: {} cells, {:.1} ms",
                cells.len(),
                elapsed.as_secs_f64() * 1000.0
            );
        }
    }
}

#[test]
fn new_grids_are_deterministic_and_clamped() {
    for gt in NEW_TYPES {
        let params = GridParams {
            grid_type: gt,
            density: 8,
        };
        let a = generate_cells(&params);
        let b = generate_cells(&params);
        assert_eq!(a, b, "{gt:?}: 同じ設定なら同じセル");

        let over = GridParams {
            grid_type: gt,
            density: GridParams::MAX_DENSITY,
        };
        assert_eq!(over.clamped_density(), gt.max_density());
    }
}
