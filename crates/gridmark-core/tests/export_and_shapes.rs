use gridmark_core::document::{Document, Symmetry};
use gridmark_core::export_common::{ExportOptions, ViewBox, cell_shape, export_view_box};
use gridmark_core::export_png::{
    ICO_SIZES, encode_ico, export_favicon_set, render_png_bytes_with_options,
};
use gridmark_core::export_svg::render_svg_from_cells_with_options;
use gridmark_core::geometry::{SpatialIndex, polygon_area};
use gridmark_core::grids::{GridParams, GridType, generate_cells};
use gridmark_core::shapes::{ShapeKind, shape_cell_indices};

fn square_doc() -> (Document, Vec<gridmark_core::grids::Cell>) {
    let doc = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 8,
        },
        ..Document::default()
    };
    let cells = generate_cells(&doc.grid);
    (doc, cells)
}

#[test]
fn trim_view_box_fits_filled_cells_with_padding() {
    let (mut doc, cells) = square_doc();
    // 各セル 115 単位。s-2-2 .. s-3-3 の 2x2 を塗る → 内容は 230 四方
    for id in ["s-2-2", "s-2-3", "s-3-2", "s-3-3"] {
        doc.fills.insert(id.into(), "#ff0000".into());
    }
    let full = export_view_box(&doc, &cells, &ExportOptions::default());
    assert_eq!(full, ViewBox::FULL);

    let opts = ExportOptions {
        trim: true,
        padding: 0.25,
        ..ExportOptions::default()
    };
    let vb = export_view_box(&doc, &cells, &opts);
    assert!((vb.side - 230.0 * 1.5).abs() < 1e-6, "side={}", vb.side);
    let cx = vb.x + vb.side / 2.0;
    assert!((cx - (40.0 + 115.0 * 3.0)).abs() < 1e-6);

    let svg = render_svg_from_cells_with_options(&doc, &cells, opts);
    assert!(svg.contains(r#"viewBox="212.5 212.5 345 345""#), "{svg}");
}

#[test]
fn trim_without_fills_falls_back_to_full_canvas() {
    let (doc, cells) = square_doc();
    let opts = ExportOptions {
        trim: true,
        ..ExportOptions::default()
    };
    assert_eq!(export_view_box(&doc, &cells, &opts), ViewBox::FULL);
}

#[test]
fn gap_shrinks_cells_and_svg_has_color_ids() {
    let (mut doc, cells) = square_doc();
    let shrunk = cell_shape(&cells[0].points, 0.2);
    let ratio = polygon_area(&shrunk) / polygon_area(&cells[0].points);
    assert!((ratio - 0.64).abs() < 1e-9);

    doc.fills.insert("s-0-0".into(), "#2DD4BF".into());
    doc.fills.insert("s-0-1".into(), "#2DD4BF".into());
    for merge in [true, false] {
        let svg = render_svg_from_cells_with_options(
            &doc,
            &cells,
            ExportOptions {
                merge_same_color: merge,
                gap: 0.2,
                ..ExportOptions::default()
            },
        );
        assert!(svg.contains(r#"id="color-2dd4bf""#), "{svg}");
    }
    // 結合 ON + 隙間ありでは、隣接セルは 1 つの塊に結合されたまま外周が内側へオフセットされる
    let merged = render_svg_from_cells_with_options(
        &doc,
        &cells,
        ExportOptions {
            merge_same_color: true,
            gap: 0.2,
            ..ExportOptions::default()
        },
    );
    assert_eq!(merged.matches('M').count(), 1);
    // 結合 OFF + 隙間ありでは、セルごとに縮小されて 2 つのポリゴンになる
    let split = render_svg_from_cells_with_options(
        &doc,
        &cells,
        ExportOptions {
            merge_same_color: false,
            gap: 0.2,
            ..ExportOptions::default()
        },
    );
    assert_eq!(split.matches("<polygon ").count(), 2);
}

#[test]
fn ico_contains_png_entries() {
    let (mut doc, cells) = square_doc();
    doc.fills.insert("s-3-3".into(), "#000000".into());
    let images: Vec<(u32, Vec<u8>)> = ICO_SIZES
        .iter()
        .map(|&s| {
            (
                s,
                render_png_bytes_with_options(&doc, &cells, s, &ExportOptions::default()).unwrap(),
            )
        })
        .collect();
    let ico = encode_ico(&images);
    assert_eq!(&ico[0..4], &[0, 0, 1, 0]);
    assert_eq!(
        u16::from_le_bytes([ico[4], ico[5]]) as usize,
        ICO_SIZES.len()
    );
    // 最初のエントリは 16px、最後（256px）は幅 0 で表す
    assert_eq!(ico[6], 16);
    assert_eq!(ico[6 + 16 * (ICO_SIZES.len() - 1)], 0);
    let offset = u32::from_le_bytes([ico[18], ico[19], ico[20], ico[21]]) as usize;
    assert_eq!(&ico[offset..offset + 4], &[137, 80, 78, 71]);
}

#[test]
fn favicon_set_writes_all_files() {
    let (mut doc, cells) = square_doc();
    doc.fills.insert("s-3-3".into(), "#000000".into());
    let dir = std::env::temp_dir().join(format!("gridmon-favicon-test-{}", std::process::id()));
    let files = export_favicon_set(&doc, &cells, &ExportOptions::default(), &dir).unwrap();
    for f in &files {
        assert!(dir.join(f).is_file(), "{f}");
    }
    assert!(files.contains(&"favicon.ico".to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn shape_tools_select_expected_cells() {
    let (_, cells) = square_doc();
    let spatial = SpatialIndex::build(&cells, 1000.0, 1000.0, 16);
    let center = |r: f64, c: f64| [40.0 + 115.0 * (c + 0.5), 40.0 + 115.0 * (r + 0.5)];
    let ids = |idx: Vec<usize>| -> Vec<String> {
        let mut v: Vec<String> = idx.into_iter().map(|i| cells[i].id.clone()).collect();
        v.sort();
        v
    };

    // 横一直線: 行 0 の 8 セル
    let line = shape_cell_indices(
        ShapeKind::Line,
        center(0.0, 0.0),
        center(0.0, 7.0),
        &cells,
        &spatial,
        Symmetry::None,
    );
    assert_eq!(line.len(), 8);

    // 矩形: (1,1)〜(2,3) の 2x3
    let rect = shape_cell_indices(
        ShapeKind::Rect,
        center(1.0, 1.0),
        center(2.0, 3.0),
        &cells,
        &spatial,
        Symmetry::None,
    );
    assert_eq!(
        ids(rect),
        vec!["s-1-1", "s-1-2", "s-1-3", "s-2-1", "s-2-2", "s-2-3"]
    );

    // 楕円: 全面に内接 → 四隅は含まない
    let ellipse = shape_cell_indices(
        ShapeKind::Ellipse,
        [40.0, 40.0],
        [960.0, 960.0],
        &cells,
        &spatial,
        Symmetry::None,
    );
    let e = ids(ellipse);
    assert!(!e.contains(&"s-0-0".to_string()));
    assert!(e.contains(&"s-3-3".to_string()));

    // クリックのみ（ドラッグなし）でも始点セルは塗る
    let click = shape_cell_indices(
        ShapeKind::Rect,
        center(5.0, 5.0),
        center(5.0, 5.0),
        &cells,
        &spatial,
        Symmetry::None,
    );
    assert_eq!(ids(click), vec!["s-5-5"]);

    // 対称: 左右対称で反対側も含む
    let sym = shape_cell_indices(
        ShapeKind::Rect,
        center(0.0, 0.0),
        center(0.0, 0.0),
        &cells,
        &spatial,
        Symmetry::Horizontal,
    );
    assert_eq!(ids(sym), vec!["s-0-0", "s-0-7"]);
}

#[test]
fn png_merged_corner_rounds_outer_contour_not_individual_cells() {
    let mut doc = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 4,
        },
        background: gridmark_core::document::Background::Transparent,
        ..Document::default()
    };
    // 中央 2x2 を同色で塗る（(1,1),(1,2),(2,1),(2,2) -> キャンバス中心 (500,500) が 4 セルの交点）
    for r in 1..=2 {
        for c in 1..=2 {
            doc.fills.insert(format!("s-{r}-{c}"), "#ff0000".into());
        }
    }
    let cells = generate_cells(&doc.grid);

    // 結合 ON + 角丸 0.4: 4 セルが 1 つの正方形になり、中央 (500,500) は完全に不透明の赤
    let merged_opts = ExportOptions {
        merge_same_color: true,
        corner: 0.4,
        ..ExportOptions::default()
    };
    let (side, merged) =
        gridmark_core::export_png::render_rgba_premultiplied_with_options(&doc, &cells, 128, &merged_opts)
            .unwrap();
    let mid = ((side / 2) * side + (side / 2)) as usize * 4;
    assert_eq!(merged[mid + 3], 255, "結合時は隣接セルの交点に穴が空かない");

    // 結合 OFF + 角丸 0.4: セルごとに角が丸まるため中央 (500,500) は透明のまま
    let split_opts = ExportOptions {
        merge_same_color: false,
        corner: 0.4,
        ..ExportOptions::default()
    };
    let (_, split) =
        gridmark_core::export_png::render_rgba_premultiplied_with_options(&doc, &cells, 128, &split_opts)
            .unwrap();
    assert_eq!(split[mid + 3], 0, "非結合時はセル単位で角が丸まる");
}

#[test]
fn fillet_round_chamfer_target_overrides_and_layer_groups() {
    use gridmark_core::export_common::{CornerStyle, CornerTarget, collect_fillet_corners};
    use gridmark_core::export_svg::render_svg_from_cells_with_options;

    // L 字図形（外角 5 個・内角 1 個）を 4x4 グリッド上に作る
    let mut doc = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 4,
        },
        ..Document::default()
    };
    for id in ["s-0-0", "s-1-0", "s-2-0", "s-2-1", "s-2-2"] {
        doc.fills.insert(id.into(), "#2563eb".into());
    }
    let cells = generate_cells(&doc.grid);

    // 1. 真円フィレット（CubicTo -> SVG 'C' コマンド）
    let opts_round = ExportOptions {
        merge_same_color: true,
        corner: 0.4,
        corner_style: CornerStyle::Round,
        corner_target: CornerTarget::Both,
        ..ExportOptions::default()
    };
    let svg_round = render_svg_from_cells_with_options(&doc, &cells, opts_round);
    assert!(svg_round.contains(" C"), "真円フィレットは 3 次ベジェ C を出力する");

    // 2. 面取り（Chamfer）は曲線コマンドを出さず直線でカットする
    let opts_chamfer = ExportOptions {
        corner_style: CornerStyle::Chamfer,
        ..opts_round
    };
    let svg_chamfer = render_svg_from_cells_with_options(&doc, &cells, opts_chamfer);
    assert!(!svg_chamfer.contains(" C") && !svg_chamfer.contains(" Q"));

    // 3. 外角のみ vs 内角のみ（L 字には外角 5、内角 1 がある）
    let corners_outer = collect_fillet_corners(
        &doc,
        &cells,
        &ExportOptions {
            corner_target: CornerTarget::Outer,
            ..opts_round
        },
    );
    assert_eq!(corners_outer.iter().filter(|c| c.is_outer).count(), 5);
    assert_eq!(corners_outer.iter().filter(|c| !c.is_outer).count(), 1);
    assert!(
        corners_outer
            .iter()
            .filter(|c| !c.is_outer)
            .all(|c| c.effective_radius == 0.0),
        "Outer 指定時は内角の有効半径が 0"
    );

    // 4. 個別オーバーライドの保存＆復元（Document JSON 往復）
    let inner_pt = corners_outer.iter().find(|c| !c.is_outer).unwrap().point;
    doc.export = ExportOptions {
        corner: 0.25,
        corner_style: CornerStyle::Round,
        corner_target: CornerTarget::Outer,
        layer_groups: true,
        ..ExportOptions::default()
    };
    doc.set_corner_override(inner_pt, 1.5, Some(CornerStyle::Chamfer), 250.0);
    let json = doc.to_json_pretty().unwrap();
    let restored = Document::from_json_str(&json).unwrap();
    assert_eq!(restored.export, doc.export);
    assert_eq!(restored.corner_overrides.len(), 1);
    assert_eq!(restored.corner_overrides[0].style, Some(CornerStyle::Chamfer));

    // 5. SVG レイヤー別グループ出力
    doc.add_layer();
    doc.fills.insert("s-0-3".into(), "#ef4444".into());
    let svg_layers = render_svg_from_cells_with_options(&doc, &cells, doc.export);
    assert!(svg_layers.contains(r#"<g id="layer-0""#));
    assert!(svg_layers.contains(r#"<g id="layer-1""#));
}

#[test]
fn outline_smoothing_diagonal_curve_and_multicolor_pinning() {
    use gridmark_core::export_common::{
        SmoothMode, SmoothScope, build_vertex_color_counts, merged_shapes_for_export,
        typical_cell_size,
    };

    // 階段状の 2 色ドット絵（緑の階段に、右下に橙 1 マスが隣接）
    let mut doc = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 8,
        },
        ..Document::default()
    };
    for id in ["s-1-1", "s-2-1", "s-2-2", "s-3-2", "s-3-3"] {
        doc.fills.insert(id.into(), "#0f766e".into());
    }
    doc.fills.insert("s-3-4".into(), "#f97316".into());
    let cells = generate_cells(&doc.grid);
    let cell_size = typical_cell_size(&cells);
    let counts = build_vertex_color_counts(&doc.fills, &cells);

    let green_cells: Vec<&_> = cells
        .iter()
        .filter(|c| doc.fills.get(&c.id).map(String::as_str) == Some("#0f766e"))
        .collect();

    // 1. Diagonal モードで階段が斜めにカットされる
    let opts_diag = ExportOptions {
        smooth_mode: SmoothMode::Diagonal,
        smooth_scope: SmoothScope::Outer,
        smooth_strength: 1.0,
        ..ExportOptions::default()
    };
    let diag_shapes = merged_shapes_for_export(&green_cells, &opts_diag, cell_size, &counts);
    assert_eq!(diag_shapes.len(), 1);
    assert!(diag_shapes[0][0].len() >= 4);

    // 2. Curve (Outer) モードで頂点が増えて滑らかになりつつ、2 色共有頂点は不動のまま保たれる
    let opts_curve = ExportOptions {
        smooth_mode: SmoothMode::Curve,
        smooth_scope: SmoothScope::Outer,
        smooth_strength: 0.8,
        ..ExportOptions::default()
    };
    let curve_shapes = merged_shapes_for_export(&green_cells, &opts_curve, cell_size, &counts);
    assert_eq!(curve_shapes.len(), 1);
    assert!(
        curve_shapes[0][0].len() > diag_shapes[0][0].len(),
        "Curve スムージングで滑らかな多頂点曲線になる"
    );
    // 緑 s-3-3 と橙 s-3-4 の共有頂点が curve 後の輪郭にそのまま残っている（隙間なし）
    let shared_vertices: Vec<[f64; 2]> = cells
        .iter()
        .find(|c| c.id == "s-3-4")
        .unwrap()
        .points
        .iter()
        .copied()
        .filter(|p| {
            let k = ((p[0] * 100.0).round() as i64, (p[1] * 100.0).round() as i64);
            counts.get(&k).copied().unwrap_or(0) >= 2
        })
        .collect();
    assert_eq!(shared_vertices.len(), 2);
    for sv in shared_vertices {
        assert!(
            curve_shapes[0][0]
                .iter()
                .any(|p| (p[0] - sv[0]).hypot(p[1] - sv[1]) < 0.1),
            "Outer モードでは 2 色共有頂点 {sv:?} がピン留めされて隙間が空かない"
        );
    }

    // 3. ExportOptions の JSON 往復
    doc.export = opts_curve;
    let json = doc.to_json_pretty().unwrap();
    let restored = Document::from_json_str(&json).unwrap();
    assert_eq!(restored.export.smooth_mode, SmoothMode::Curve);
    assert_eq!(restored.export.smooth_scope, SmoothScope::Outer);
    assert!((restored.export.smooth_strength - 0.8).abs() < 1e-9);

    // 4. 長い棒（10x1）でも Curve(100%) で先端だけがセル基準で丸まり、中腹の直線幅が痩せない
    let mut bar_doc = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 12,
        },
        ..Document::default()
    };
    for c in 1..11 {
        bar_doc.fills.insert(format!("s-5-{c}"), "#38bdf8".into());
    }
    let bar_cells = generate_cells(&bar_doc.grid);
    let bar_cell_size = typical_cell_size(&bar_cells);
    let bar_counts = build_vertex_color_counts(&bar_doc.fills, &bar_cells);
    let painted: Vec<&_> = bar_cells
        .iter()
        .filter(|c| bar_doc.fills.contains_key(&c.id))
        .collect();
    let bar_opts = ExportOptions {
        smooth_mode: SmoothMode::Curve,
        smooth_scope: SmoothScope::All,
        smooth_strength: 1.0,
        ..ExportOptions::default()
    };
    let bar_shapes = merged_shapes_for_export(&painted, &bar_opts, bar_cell_size, &bar_counts);
    assert_eq!(bar_shapes.len(), 1);
    let contour = &bar_shapes[0][0];
    let min_x = contour.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let max_x = contour.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
    let min_y = contour.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let max_y = contour.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    // 元の棒の左右端（10 セル長）から 1 セル未満の切り込みに収まり、中腹の Y 幅がそのまま保たれる
    let top_flat_pts = contour
        .iter()
        .filter(|p| (p[1] - min_y).abs() < 1e-3)
        .collect::<Vec<_>>();
    assert!(
        top_flat_pts.len() >= 2,
        "長い棒の上辺に直線区間が残る（先端だけがセル基準で丸まる）"
    );
    let flat_span = top_flat_pts
        .iter()
        .map(|p| p[0])
        .fold(f64::NEG_INFINITY, f64::max)
        - top_flat_pts
            .iter()
            .map(|p| p[0])
            .fold(f64::INFINITY, f64::min);
    assert!(
        flat_span > (max_x - min_x) * 0.7,
        "長い棒の大部分（70%以上）が直線幅を保ったまま維持される（flat_span={flat_span}, total={}, height={}）",
        max_x - min_x,
        max_y - min_y
    );
}

#[test]
fn brick_t_junction_pinning_and_curve_fillet_corner_filter() {
    use gridmark_core::document::Background;
    use gridmark_core::export_common::{
        SmoothMode, SmoothScope, build_vertex_color_counts, collect_fillet_corners,
        merged_shapes_for_export, typical_cell_size,
    };
    use gridmark_core::export_png::render_rgba_premultiplied_with_options;
    use gridmark_core::script::{Recipe, apply_recipe};

    // 1. brick グリッド（段ズレで 3 色 T 字接合が発生する）で A1 / A2 と同じ 3 色構成を作る
    let recipe_json = r##"{
        "grid": {"type": "brick", "density": 10},
        "background": "white",
        "ops": [
            {"op": "rect", "from": [0.1, 0.1], "to": [0.9, 0.5], "color": "#1e3a8a"},
            {"op": "rect", "from": [0.1, 0.5], "to": [0.9, 0.9], "color": "#f97316"},
            {"op": "rect", "from": [0.35, 0.35], "to": [0.65, 0.65], "color": "#10b981"}
        ]
    }"##;
    let mut doc = Document {
        background: Background::White,
        ..Document::default()
    };
    apply_recipe(&mut doc, &Recipe::from_json_str(recipe_json).unwrap());
    let cells = generate_cells(&doc.grid);

    // Outer / All のどちらでも緑周辺の内部領域に白い隙間ピクセルが 0 個であること
    for scope in [SmoothScope::Outer, SmoothScope::All] {
        let opts = ExportOptions {
            smooth_mode: SmoothMode::Curve,
            smooth_scope: scope,
            smooth_strength: 0.8,
            ..ExportOptions::default()
        };
        let (size, rgba) =
            render_rgba_premultiplied_with_options(&doc, &cells, 256, &opts).unwrap();
        let mut white_gaps = 0usize;
        for y in 70..185 {
            for x in 75..180 {
                let idx = ((y * size + x) * 4) as usize;
                let (r, g, b) = (rgba[idx], rgba[idx + 1], rgba[idx + 2]);
                if r > 240 && g > 240 && b > 240 {
                    white_gaps += 1;
                }
            }
        }
        assert_eq!(
            white_gaps, 0,
            "brick 3色 T 字接合（{scope:?}）で内部に白い隙間が出ないこと（white_gaps={white_gaps}）"
        );
    }

    // 2. Curve ON 時に collect_fillet_corners が緩やかな曲線頂点（>165°）を除外する
    let mut sq = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 12,
        },
        export: ExportOptions {
            smooth_mode: SmoothMode::Curve,
            smooth_scope: SmoothScope::Outer,
            smooth_strength: 1.0,
            ..ExportOptions::default()
        },
        ..Document::default()
    };
    for r in 2..10 {
        for c in 2..10 {
            sq.fills.insert(format!("s-{r}-{c}"), "#0f766e".into());
        }
    }
    let sq_cells = generate_cells(&sq.grid);
    let sq_counts = build_vertex_color_counts(&sq.fills, &sq_cells);
    let sq_group: Vec<&_> = sq_cells
        .iter()
        .filter(|c| sq.fills.contains_key(&c.id))
        .collect();
    let raw_shapes = merged_shapes_for_export(&sq_group, &sq.export, typical_cell_size(&sq_cells), &sq_counts);
    let raw_vertex_count: usize = raw_shapes.iter().flatten().map(Vec::len).sum();
    let filtered_corners = collect_fillet_corners(&sq, &sq_cells, &sq.export);
    assert!(
        filtered_corners.len() < raw_vertex_count,
        "緩やかな曲線頂点が角丸ハンドル対象から除外される（filtered={} < raw={raw_vertex_count}）",
        filtered_corners.len()
    );
}

#[test]
fn checkerboard_2color_saddle_and_outer_t_junction_no_gaps() {
    use gridmark_core::document::Background;
    use gridmark_core::export_common::{
        SmoothMode, SmoothScope, build_vertex_color_counts, merged_shapes_for_export,
        typical_cell_size,
    };
    use gridmark_core::export_png::render_rgba_premultiplied_with_options;
    use gridmark_core::script::{Recipe, apply_recipe};

    // 1. 2 色市松模様（2x2 ブロック、行 1..7 x 列 2..6）で X 字サドル点と外周 2 色 T 字点を検証
    let checker_recipe = r##"{
        "grid": {"type": "square", "density": 8},
        "background": "white",
        "ops": [
            {"op": "text", "legend": {"a": "#1e3a8a", "b": "#f97316"}, "rows": [
                "........",
                "..aabb..",
                "..aabb..",
                "..bbaa..",
                "..bbaa..",
                "..aabb..",
                "..aabb..",
                "........"
            ]}
        ]
    }"##;
    let mut doc = Document {
        background: Background::White,
        ..Document::default()
    };
    apply_recipe(&mut doc, &Recipe::from_json_str(checker_recipe).unwrap());
    let cells = generate_cells(&doc.grid);

    for mode in [SmoothMode::Curve, SmoothMode::Diagonal] {
        let opts = ExportOptions {
            smooth_mode: mode,
            smooth_scope: SmoothScope::All,
            smooth_strength: 1.0,
            ..ExportOptions::default()
        };
        let (size, rgba) =
            render_rgba_premultiplied_with_options(&doc, &cells, 256, &opts).unwrap();
        let mut white_gaps = 0usize;
        for y in 60..196 {
            for x in 80..176 {
                let idx = ((y * size + x) * 4) as usize;
                let (r, g, b) = (rgba[idx], rgba[idx + 1], rgba[idx + 2]);
                if r > 240 && g > 240 && b > 240 {
                    white_gaps += 1;
                }
            }
        }
        assert_eq!(
            white_gaps, 0,
            "2色市松模様（{mode:?}, All）で内部に白い穴・隙間が出ないこと（white_gaps={white_gaps}）"
        );
    }

    // 2. 内部に完全に囲まれた 2 色パーツは SmoothScope::All + Curve で従来通り滑らかに曲線化される
    let mut nested = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 8,
        },
        ..Document::default()
    };
    for r in 1..7 {
        for c in 1..7 {
            let color = if (3..5).contains(&r) && (3..5).contains(&c) {
                "#f97316"
            } else {
                "#0f766e"
            };
            nested.fills.insert(format!("s-{r}-{c}"), color.into());
        }
    }
    let n_cells = generate_cells(&nested.grid);
    let n_counts = build_vertex_color_counts(&nested.fills, &n_cells);
    let inner_group: Vec<&_> = n_cells
        .iter()
        .filter(|c| nested.fills.get(&c.id).map(String::as_str) == Some("#f97316"))
        .collect();
    let opts = ExportOptions {
        smooth_mode: SmoothMode::Curve,
        smooth_scope: SmoothScope::All,
        smooth_strength: 0.8,
        ..ExportOptions::default()
    };
    let inner_shapes =
        merged_shapes_for_export(&inner_group, &opts, typical_cell_size(&n_cells), &n_counts);
    assert_eq!(inner_shapes.len(), 1);
    assert!(
        inner_shapes[0][0].len() > 4,
        "内部に囲まれた 2 色パーツは SmoothScope::All + Curve で滑らかに曲線化される（len={}）",
        inner_shapes[0][0].len()
    );
}

/// P0/P1 セキュリティ・安全性・エッジケースのリグレッションテスト。
#[test]
fn hardening_regressions_non_ascii_nan_xml_escape_case_and_guides() {
    use gridmark_core::arrangement::GuideShape;
    use gridmark_core::export_common::SmoothMode;
    use gridmark_core::geometry::parse_hex_color;
    use gridmark_core::script::Recipe;

    // 1. 非 ASCII 6/8 バイト文字列で UTF-8 境界パニックしない
    assert_eq!(parse_hex_color("ああ"), None);
    assert_eq!(parse_hex_color("#ああ"), None);
    assert_eq!(parse_hex_color("あいう"), None);

    // 2. NaN / Inf を含む ExportOptions でも SVG に "NaN" / "inf" が出ない
    let mut doc = Document::default();
    doc.fills.insert("s-1-1".into(), "#FF0000".into());
    doc.fills.insert("s-1-2".into(), "#ff0000".into());
    let cells = generate_cells(&doc.grid);
    let bad_opts = ExportOptions {
        trim: true,
        padding: f64::NAN,
        gap: f64::INFINITY,
        corner: f64::NAN,
        smooth_mode: SmoothMode::Curve,
        smooth_strength: f64::NAN,
        ..ExportOptions::default()
    };
    let svg = render_svg_from_cells_with_options(&doc, &cells, bad_opts);
    assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");

    // 3. 大文字/小文字混在の色（#FF0000 と #ff0000）が同色として 1 つの path に結合される
    let normal_svg = render_svg_from_cells_with_options(&doc, &cells, ExportOptions::default());
    assert_eq!(normal_svg.matches("<path ").count(), 1, "{normal_svg}");

    // 4. 不正な色文字列が SVG 属性として XML エスケープされる
    let mut evil = Document::default();
    evil.fills
        .insert("s-0-0".into(), r#"#ff0000" onclick="alert(1)"#.into());
    let evil_svg = render_svg_from_cells_with_options(&evil, &cells, ExportOptions::default());
    assert!(!evil_svg.contains(r#"onclick="alert"#), "{evil_svg}");
    assert!(evil_svg.contains("&quot;"), "{evil_svg}");

    // 5. ガイド分割セルが "guide-" プレフィックスを持ち Rings ("g-") と衝突せず clear できる
    let mut gdoc = Document::default();
    gdoc.guides.push(GuideShape::Circle {
        cx: 500.0,
        cy: 500.0,
        r: 200.0,
    });
    let gcells = gdoc.generate_cells();
    assert!(
        gcells.iter().any(|c| c.id.starts_with("guide-")),
        "ガイド分割セルが guide- プレフィックスを持つ"
    );
    for c in &gcells {
        gdoc.fills.insert(c.id.clone(), "#112233".into());
    }
    gdoc.clear_current_grid_fills();
    assert!(
        gdoc.fills.is_empty(),
        "clear_current_grid_fills でガイド分割セルも消去される"
    );

    // 6. コメントを挟んだ末尾カンマ付きレシピ JSON がパースできる
    let recipe_json = r#"{
        "ops": [
            {"op": "rect", "from": [0.1, 0.1], "to": [0.5, 0.5]}, /* trailing comma */
        ], // trailing comma
    }"#;
    let parsed = Recipe::from_json_str(recipe_json).expect("relaxed json should parse");
    assert_eq!(parsed.ops.len(), 1);
}
