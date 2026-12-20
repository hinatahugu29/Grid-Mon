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
