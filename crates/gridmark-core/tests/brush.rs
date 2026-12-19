use gridmark_core::brush::{MAX_BRUSH_SIZE, brush_cells, brush_radius, connected_region};
use gridmark_core::document::Fills;
use gridmark_core::geometry::{SpatialIndex, build_adjacency};
use gridmark_core::grids::{Cell, GridParams, GridType, generate_cells};
use gridmark_core::selection::typical_cell_size;

fn setup(grid_type: GridType) -> (Vec<Cell>, SpatialIndex, Vec<Vec<usize>>) {
    let cells = generate_cells(&GridParams {
        grid_type,
        density: 8,
    });
    let spatial = SpatialIndex::build(&cells, 1000.0, 1000.0, 16);
    let adjacency = build_adjacency(&cells);
    (cells, spatial, adjacency)
}

fn idx_of(cells: &[Cell], id: &str) -> usize {
    cells.iter().position(|c| c.id == id).unwrap()
}

/// 正方形 8x8 グリッドの (r, c) セルの中心。
fn center(r: f64, c: f64) -> [f64; 2] {
    [40.0 + 115.0 * (c + 0.5), 40.0 + 115.0 * (r + 0.5)]
}

#[test]
fn brush_size_one_is_single_cell_and_grows() {
    let (cells, spatial, adj) = setup(GridType::Square);
    let size = typical_cell_size(&cells);
    let pt = center(3.0, 3.0);

    let one = brush_cells(pt, 1, size, &cells, &spatial, &adj);
    assert_eq!(one, vec![idx_of(&cells, "s-3-3")]);

    // 太さ 2: 中心＋上下左右の 4 マス（斜めは半径外）
    let mut two = brush_cells(pt, 2, size, &cells, &spatial, &adj);
    two.sort();
    let mut expected: Vec<usize> = ["s-3-3", "s-2-3", "s-4-3", "s-3-2", "s-3-4"]
        .iter()
        .map(|id| idx_of(&cells, id))
        .collect();
    expected.sort();
    assert_eq!(two, expected);

    // 太さが増えるほど範囲は広がり、最大でもグリッド外へは出ない
    let mut prev = two.len();
    for s in 3..=MAX_BRUSH_SIZE {
        let n = brush_cells(pt, s, size, &cells, &spatial, &adj).len();
        assert!(n > prev, "size {s}: {n} <= {prev}");
        assert!(n <= cells.len());
        prev = n;
    }
    // 範囲外の値は丸める
    assert_eq!(brush_radius(0, size), 0.0);
    assert_eq!(brush_radius(99, size), brush_radius(MAX_BRUSH_SIZE, size));
}

#[test]
fn brush_works_on_other_grids_and_outside_is_empty() {
    for gt in GridType::ALL {
        let (cells, spatial, adj) = setup(gt);
        let size = typical_cell_size(&cells);
        let pt = [500.0, 500.0];
        let one = brush_cells(pt, 1, size, &cells, &spatial, &adj);
        let three = brush_cells(pt, 3, size, &cells, &spatial, &adj);
        if one.is_empty() {
            continue;
        }
        assert_eq!(one.len(), 1);
        assert!(three.len() > 3, "{gt:?}: {}", three.len());
        assert!(three.contains(&one[0]));
    }
    let (cells, spatial, adj) = setup(GridType::Square);
    let size = typical_cell_size(&cells);
    assert!(brush_cells([5.0, 5.0], 3, size, &cells, &spatial, &adj).is_empty());
}

#[test]
fn connected_region_follows_same_color_only() {
    let (cells, _, adj) = setup(GridType::Square);
    let mut fills = Fills::new();
    for id in ["s-0-0", "s-0-1", "s-1-1"] {
        fills.insert(id.into(), "#ff0000".into());
    }
    fills.insert("s-0-2".into(), "#00ff00".into());
    // 斜めにだけ接する同色は含まない
    fills.insert("s-2-2".into(), "#ff0000".into());

    let mut region = connected_region(&cells, &adj, &fills, idx_of(&cells, "s-0-0"));
    region.sort();
    let mut expected: Vec<usize> = ["s-0-0", "s-0-1", "s-1-1"]
        .iter()
        .map(|id| idx_of(&cells, id))
        .collect();
    expected.sort();
    assert_eq!(region, expected);

    // 未塗りの領域は未塗り同士でつながる
    let empty = connected_region(&cells, &adj, &fills, idx_of(&cells, "s-7-7"));
    assert_eq!(empty.len(), cells.len() - 5);
    assert!(connected_region(&cells, &adj, &fills, usize::MAX).is_empty());
}
