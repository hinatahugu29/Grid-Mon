use std::collections::HashSet;
use std::time::Instant;

use gridmark_core::DRAW_SIZE;
use gridmark_core::geometry::{SpatialIndex, build_cell_meshes, polygon_area, triangulate_polygon};
use gridmark_core::grids::{GridParams, GridType, generate_cells};

#[test]
fn square_grid_counts_ids_and_area() {
    for density in [3, 8, 16, 24] {
        let cells = generate_cells(&GridParams {
            grid_type: GridType::Square,
            density,
        });
        assert_eq!(cells.len(), (density * density) as usize);

        let ids: HashSet<&str> = cells.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids.len(), cells.len(), "セル ID は一意である必要がある");

        let total_area: f64 = cells.iter().map(|c| polygon_area(&c.points)).sum();
        let expected_area = DRAW_SIZE * DRAW_SIZE;
        assert!(
            (total_area - expected_area).abs() < 1e-4,
            "四角グリッドの面積合計が描画領域と一致すること: got {total_area}, expected {expected_area}"
        );
    }
}

#[test]
fn diag_grid_counts_and_area() {
    for density in [3, 8, 24] {
        let cells = generate_cells(&GridParams {
            grid_type: GridType::Diag,
            density,
        });
        assert_eq!(cells.len(), (density * density * 4) as usize);
        let ids: HashSet<&str> = cells.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids.len(), cells.len());

        let total_area: f64 = cells.iter().map(|c| polygon_area(&c.points)).sum();
        let expected_area = DRAW_SIZE * DRAW_SIZE;
        assert!((total_area - expected_area).abs() < 1e-4);
    }
}

#[test]
fn circle_in_square_grid_counts_and_area() {
    for density in [3, 8, 12] {
        let cells = generate_cells(&GridParams {
            grid_type: GridType::CircleInSquare,
            density,
        });
        assert_eq!(cells.len(), (density * density * 5) as usize);
        let ids: HashSet<&str> = cells.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids.len(), cells.len());

        let total_area: f64 = cells.iter().map(|c| polygon_area(&c.points)).sum();
        let expected_area = DRAW_SIZE * DRAW_SIZE;
        assert!(
            (total_area - expected_area).abs() < 1e-2,
            "円 in 四角の面積合計が描画領域と一致すること: got {total_area}, expected {expected_area}"
        );
    }
}

#[test]
fn all_grid_types_deterministic_and_unique_ids() {
    for grid_type in GridType::ALL {
        for density in [3, 8, 24] {
            let params = GridParams { grid_type, density };
            let cells_a = generate_cells(&params);
            let cells_b = generate_cells(&params);
            assert_eq!(cells_a, cells_b, "グリッド生成は決定的である必要がある");
            assert!(!cells_a.is_empty());

            let ids: HashSet<&str> = cells_a.iter().map(|c| c.id.as_str()).collect();
            assert_eq!(ids.len(), cells_a.len());

            // 全セルの三角形分割後の面積合計が元ポリゴン面積と一致すること
            for cell in &cells_a {
                let orig_area = polygon_area(&cell.points);
                let tris = triangulate_polygon(&cell.points);
                assert!(!tris.is_empty(), "セル {} の三角形分割が空", cell.id);
                let tri_area: f64 = tris
                    .iter()
                    .map(|&[a, b, c]| {
                        polygon_area(&[cell.points[a], cell.points[b], cell.points[c]])
                    })
                    .sum();
                assert!(
                    (orig_area - tri_area).abs() < 1e-3,
                    "セル {} の三角形分割面積が一致しない: orig={orig_area}, tri={tri_area}",
                    cell.id
                );
            }
        }
    }
}

#[test]
fn performance_smoke_max_density_generation_and_hit_test() {
    let params = GridParams {
        grid_type: GridType::Diag,
        density: 24,
    };
    let start = Instant::now();
    let cells = generate_cells(&params);
    let gen_elapsed = start.elapsed();

    let mesh_start = Instant::now();
    let meshes = build_cell_meshes(&cells);
    let mesh_elapsed = mesh_start.elapsed();

    let idx_start = Instant::now();
    let index = SpatialIndex::build(&cells, 1000.0, 1000.0, 32);
    let idx_elapsed = idx_start.elapsed();

    assert_eq!(cells.len(), meshes.len());
    assert!(index.hit_test([500.0, 500.0], &cells).is_some());

    let hit_start = Instant::now();
    let mut hits = 0usize;
    for i in 0..10_000 {
        let x = 50.0 + ((i * 37) % 900) as f64;
        let y = 50.0 + ((i * 73) % 900) as f64;
        if index.hit_test([x, y], &cells).is_some() {
            hits += 1;
        }
    }
    let hit_elapsed = hit_start.elapsed();
    assert!(hits > 9000);

    println!(
        "[perf] Diag density=24 ({} cells): gen={:?}, mesh={:?}, spatial_idx={:?}, 10k_hit_test={:?}",
        cells.len(),
        gen_elapsed,
        mesh_elapsed,
        idx_elapsed,
        hit_elapsed
    );

    // デバッグビルドでも極端に遅くないことを確認（リリースでの実測は別途確認）
    assert!(
        gen_elapsed.as_millis() < 200,
        "グリッド生成が遅すぎます: {gen_elapsed:?}"
    );
    assert!(
        mesh_elapsed.as_millis() < 500,
        "メッシュ生成が遅すぎます: {mesh_elapsed:?}"
    );
    assert!(
        idx_elapsed.as_millis() < 200,
        "空間インデックス構築が遅すぎます: {idx_elapsed:?}"
    );
}
