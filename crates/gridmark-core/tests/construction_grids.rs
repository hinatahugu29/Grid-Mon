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

#[test]
fn custom_guides_slice_intersection_symmetry_snap_and_recipe() {
    use gridmark_core::arrangement::{
        GuidePreset, GuideShape, preset_guides, slice_cells_with_guides, snap_guide_point,
        symmetry_guide_shapes,
    };
    use gridmark_core::document::{Document, Symmetry};
    use gridmark_core::script::{Recipe, apply_recipe};

    // 1. ヴェシカ・ピスキス（重なる2つの円）をガイドのみモードで切り分けると、
    //    左三日月・中央レンズ・右三日月・外周(穴分割)の交差領域すべてがセルになる
    let guides = preset_guides(GuidePreset::VesicaPiscis);
    let cells = slice_cells_with_guides(&[], &guides, true);
    assert!(cells.len() >= 4, "交差領域を含めて 4 セル以上: {}", cells.len());
    let total: f64 = cells.iter().map(|c| polygon_area(&c.points)).sum();
    let expected = DRAW_SIZE * DRAW_SIZE;
    assert!((total - expected).abs() / expected < 1e-3);

    // 2. ハイブリッドモード（四角 4x4 + 中央に円 1 つ）でセルが増え、全面積が一致する
    let base = generate_cells(&GridParams {
        grid_type: GridType::Square,
        density: 4,
    });
    let circle = GuideShape::Circle {
        cx: 500.0,
        cy: 500.0,
        r: 200.0,
    };
    let hybrid = slice_cells_with_guides(&base, std::slice::from_ref(&circle), false);
    assert!(hybrid.len() > base.len(), "円が通るセルが細分化される");
    let h_total: f64 = hybrid.iter().map(|c| polygon_area(&c.points)).sum();
    assert!((h_total - expected).abs() / expected < 1e-3);

    // 3. 対称配置（左に円を置くと Horizontal で 2 つになる）
    let left_circle = GuideShape::Circle {
        cx: 350.0,
        cy: 500.0,
        r: 150.0,
    };
    let sym = symmetry_guide_shapes(&left_circle, Symmetry::Horizontal);
    assert_eq!(sym.len(), 2);

    // 4. スナップ（中心付近の点が [500, 500] へ吸着）
    let (snapped, hit) = snap_guide_point([505.0, 496.0], &base, &guides, 15.0);
    assert!(hit);
    assert_eq!(snapped, [500.0, 500.0]);

    // 5. レシピからの guides_only + guides 指定、交差中央セルの塗り、JSON 往復
    let recipe_json = r##"{
        "guides_only": true,
        "guides": [
            {"kind": "circle", "center": [0.4, 0.5], "radius": 0.28},
            {"kind": "circle", "center": [0.6, 0.5], "radius": 0.28}
        ],
        "color": "#2dd4bf",
        "ops": [
            {"op": "point", "at": [0.5, 0.5]}
        ]
    }"##;
    let recipe = Recipe::from_json_str(recipe_json).unwrap();
    assert!(recipe.notes.is_empty(), "{:?}", recipe.notes);
    let mut doc = Document::default();
    let report = apply_recipe(&mut doc, &recipe);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert!(doc.guides_only);
    assert_eq!(doc.guides.len(), 2);
    assert_eq!(doc.fills.len(), 1, "中央のレンズ交差領域だけが塗られる");

    let saved = doc.to_json_pretty().unwrap();
    let restored = Document::from_json_str(&saved).unwrap();
    assert_eq!(restored.guides, doc.guides);
    assert_eq!(restored.guides_only, doc.guides_only);
}
