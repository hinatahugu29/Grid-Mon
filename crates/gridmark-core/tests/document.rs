use gridmark_core::document::{
    Background, DOCUMENT_VERSION, Document, Fills, History, Symmetry, flood_fill, remap_fills,
    symmetry_points,
};
use gridmark_core::export_png::{DEFAULT_PNG_SIZE, render_png_bytes};
use gridmark_core::export_svg::{render_svg, render_svg_merged, union_cell_polygons};
use gridmark_core::geometry::{SpatialIndex, build_adjacency, polygon_area};
use gridmark_core::grids::{GridParams, GridType, generate_cells};

#[test]
fn symmetry_horizontal_hits_mirrored_cell() {
    let params = GridParams {
        grid_type: GridType::Square,
        density: 8,
    };
    let cells = generate_cells(&params);
    let index = SpatialIndex::build(&cells, 1000.0, 1000.0, 16);

    // 左端列 (row=0, col=0) の中心付近をクリック
    let pt = [40.0 + 57.5, 40.0 + 57.5];
    let pts = symmetry_points(pt, Symmetry::Horizontal);
    assert_eq!(pts.len(), 2);

    let hit0 = index.hit_test(pts[0], &cells).unwrap();
    let hit1 = index.hit_test(pts[1], &cells).unwrap();
    assert_eq!(cells[hit0].id, "s-0-0");
    assert_eq!(cells[hit1].id, "s-0-7");
}

#[test]
fn document_json_roundtrip_and_broken_json_safety() {
    let mut doc = Document {
        grid: GridParams {
            grid_type: GridType::Hex,
            density: 10,
        },
        background: Background::Black,
        symmetry: Symmetry::Both,
        ..Default::default()
    };
    doc.fills.insert("h-0-0".to_string(), "#2dd4bf".to_string());

    let json = doc.to_json_pretty().unwrap();
    let loaded = Document::from_json_str(&json).unwrap();
    assert_eq!(doc, loaded);

    // 未知フィールドは無視、欠落は既定値補完
    let partial = r##"{ "unknown_future_field": 123, "fills": { "s-0-0": "#ffffff" } }"##;
    let parsed = Document::from_json_str(partial).unwrap();
    assert_eq!(parsed.app, "grid-mon");
    assert_eq!(parsed.version, DOCUMENT_VERSION);
    assert_eq!(
        parsed.fills.get("s-0-0").map(String::as_str),
        Some("#ffffff")
    );

    // 壊れた JSON ではエラーになり元の状態を壊さない
    assert!(Document::from_json_str("{ invalid json").is_err());
}

#[test]
fn svg_export_contains_only_filled_polygons_and_no_grid_lines() {
    let mut doc = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 4,
        },
        background: Background::Transparent,
        ..Default::default()
    };
    doc.fills.insert("s-0-0".to_string(), "#2dd4bf".to_string());
    doc.fills.insert("s-0-1".to_string(), "#2dd4bf".to_string());
    doc.fills.insert("s-1-1".to_string(), "#f59e0b".to_string());

    let svg = render_svg(&doc);
    assert_eq!(svg.matches("<polygon ").count(), 3);
    assert!(!svg.contains("<line"), "グリッド線を含めてはいけない");
    assert!(!svg.contains("<rect"), "透明背景では背景 rect を出さない");
    assert!(svg.contains(r##"<g id="color-2dd4bf" fill="#2dd4bf">"##));
    assert!(svg.contains(r##"<g id="color-f59e0b" fill="#f59e0b">"##));

    // 白背景のテスト
    doc.background = Background::White;
    let svg_white = render_svg(&doc);
    assert!(svg_white.contains(r##"fill="#ffffff""##));
}

#[test]
fn svg_union_merges_adjacent_cells_and_handles_holes() {
    let mut doc = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 4,
        },
        ..Default::default()
    };
    // 3x3 のリング状（中央 1-1 を抜いたドーナツ形状）を同色で塗る
    for r in 0..3 {
        for c in 0..3 {
            if r == 1 && c == 1 {
                continue;
            }
            doc.fills
                .insert(format!("s-{r}-{c}"), "#2dd4bf".to_string());
        }
    }

    let cells = generate_cells(&doc.grid);
    let filled_cells: Vec<_> = cells
        .iter()
        .filter(|c| doc.fills.contains_key(&c.id))
        .collect();
    let shapes = union_cell_polygons(&filled_cells);
    // 1つの外周 + 1つの穴（合計2輪郭の1形状）に統合されること
    assert_eq!(shapes.len(), 1, "連結した同色セルは1形状に統合されること");
    assert_eq!(shapes[0].len(), 2, "外周と内側の穴で2輪郭になること");

    // 外周面積 - 穴面積 == 8セル分の面積
    let outer_area = polygon_area(&shapes[0][0]);
    let hole_area = polygon_area(&shapes[0][1]);
    let cell_area = (920.0 / 4.0) * (920.0 / 4.0);
    assert!(((outer_area - hole_area) - cell_area * 8.0).abs() < 1e-1);

    let svg = render_svg_merged(&doc);
    assert_eq!(svg.matches("<path ").count(), 1);
    assert!(svg.contains(r##"fill="#2dd4bf""##));
    assert!(svg.contains(r#"fill-rule="evenodd""#));
}

#[test]
fn png_export_produces_valid_png_signature() {
    let mut doc = Document::default();
    doc.fills.insert("s-0-0".to_string(), "#2dd4bf".to_string());
    for size in [512, DEFAULT_PNG_SIZE, 2048] {
        let bytes = render_png_bytes(&doc, size).unwrap();
        assert!(bytes.len() > 64);
        assert_eq!(&bytes[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    }
}

#[test]
fn history_undo_redo_works() {
    let mut history = History::default();
    let mut current = std::collections::HashMap::new();

    history.push(current.clone());
    current.insert("s-0-0".to_string(), "#111111".to_string());

    assert!(history.can_undo());
    assert!(!history.can_redo());

    current = history.undo(current).unwrap();
    assert!(current.is_empty());
    assert!(history.can_redo());

    current = history.redo(current).unwrap();
    assert_eq!(current.get("s-0-0").map(String::as_str), Some("#111111"));
}

#[test]
fn flood_fill_and_color_replace_work() {
    let mut doc = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 5,
        },
        ..Default::default()
    };
    let cells = generate_cells(&doc.grid);
    let adj = build_adjacency(&cells);

    // 3x3 の枠を描いて中央 (2,2) を囲う
    for r in 1..=3 {
        for c in 1..=3 {
            if r == 2 && c == 2 {
                continue;
            }
            doc.fills
                .insert(format!("s-{r}-{c}"), "#2dd4bf".to_string());
        }
    }

    // 中央 (2,2) をバケツ塗りすると中央1セルだけが塗られること
    let center_idx = cells.iter().position(|c| c.id == "s-2-2").unwrap();
    assert!(flood_fill(
        &cells,
        &adj,
        &mut doc.fills,
        center_idx,
        Some("#f59e0b")
    ));
    assert_eq!(doc.fills.get("s-2-2").map(String::as_str), Some("#f59e0b"));
    assert_eq!(doc.fills.get("s-0-0"), None, "枠の外側へ漏れてはいけない");

    // 使用色一覧の確認
    let used = doc.used_colors_in_grid(&cells);
    assert_eq!(used.len(), 2);
    assert_eq!(used[0], ("#2dd4bf".to_string(), 8));
    assert_eq!(used[1], ("#f59e0b".to_string(), 1));

    // 一括色置換
    let replaced = doc.replace_color_in_grid(&cells, "#2dd4bf", "#6366f1");
    assert_eq!(replaced, 8);
    assert_eq!(doc.fills.get("s-1-1").map(String::as_str), Some("#6366f1"));
    assert_eq!(doc.fills.get("s-2-2").map(String::as_str), Some("#f59e0b"));
}

fn square_cells(density: u32) -> Vec<gridmark_core::grids::Cell> {
    generate_cells(&GridParams {
        grid_type: GridType::Square,
        density,
    })
}

#[test]
fn rotate4_hits_four_corners() {
    let cells = square_cells(8);
    let index = SpatialIndex::build(&cells, 1000.0, 1000.0, 16);
    let pt = [40.0 + 57.5, 40.0 + 57.5];
    let pts = symmetry_points(pt, Symmetry::Rotate4);
    assert_eq!(pts.len(), 4);
    let mut ids: Vec<String> = pts
        .iter()
        .map(|&p| cells[index.hit_test(p, &cells).unwrap()].id.clone())
        .collect();
    ids.sort();
    assert_eq!(ids, vec!["s-0-0", "s-0-7", "s-7-0", "s-7-7"]);
}

#[test]
fn kaleido_points_keep_distance_from_center() {
    let pt = [620.0, 410.0];
    let r = ((pt[0] - 500.0f64).powi(2) + (pt[1] - 500.0f64).powi(2)).sqrt();
    for (sym, n) in [
        (Symmetry::Kaleido4, 8),
        (Symmetry::Kaleido6, 12),
        (Symmetry::Rotate8, 8),
    ] {
        let pts = symmetry_points(pt, sym);
        assert_eq!(pts.len(), n);
        assert_eq!(pts[0], pt);
        for p in pts {
            let d = ((p[0] - 500.0).powi(2) + (p[1] - 500.0).powi(2)).sqrt();
            assert!((d - r).abs() < 1e-6);
        }
    }
}

#[test]
fn symmetry_serde_roundtrip_new_modes() {
    let doc = Document {
        symmetry: Symmetry::Kaleido6,
        ..Document::default()
    };
    let json = doc.to_json_pretty().unwrap();
    assert!(json.contains("\"kaleido6\""));
    assert_eq!(
        Document::from_json_str(&json).unwrap().symmetry,
        Symmetry::Kaleido6
    );
}

#[test]
fn remap_density_up_and_down_preserves_shape() {
    let c8 = square_cells(8);
    let c16 = square_cells(16);
    let mut fills = Fills::new();
    fills.insert("s-0-0".into(), "#ff0000".into());
    fills.insert("h-1-1".into(), "#00ff00".into()); // 他グリッドの塗りは保持される

    let up = remap_fills(&fills, &c8, &c16, false);
    let mut up_ids: Vec<&String> = up.keys().filter(|k| k.starts_with("s-")).collect();
    up_ids.sort();
    assert_eq!(up_ids, vec!["s-0-0", "s-0-1", "s-1-0", "s-1-1"]);
    assert_eq!(up.get("h-1-1").map(String::as_str), Some("#00ff00"));

    let down = remap_fills(&up, &c16, &c8, false);
    let down_ids: Vec<&String> = down.keys().filter(|k| k.starts_with("s-")).collect();
    assert_eq!(down_ids, vec!["s-0-0"]);
    assert_eq!(down.get("s-0-0").map(String::as_str), Some("#ff0000"));
}

#[test]
fn remap_across_grid_types_keeps_source() {
    let square = square_cells(8);
    let hex = generate_cells(&GridParams {
        grid_type: GridType::Hex,
        density: 8,
    });
    let mut fills = Fills::new();
    for c in &square {
        fills.insert(c.id.clone(), "#123456".into());
    }
    let out = remap_fills(&fills, &square, &hex, true);
    assert_eq!(
        out.keys().filter(|k| k.starts_with("s-")).count(),
        square.len()
    );
    let hex_filled = out.keys().filter(|k| k.starts_with("h-")).count();
    assert!(hex_filled > hex.len() / 2, "hex_filled={hex_filled}");
}

#[test]
fn history_of_documents_restores_grid_and_symmetry() {
    let mut history: History<Document> = History::default();
    let before = Document::default();
    let mut after = before.clone();
    after.grid.density = 12;
    after.symmetry = Symmetry::Rotate6;
    history.push(before.clone());
    let restored = history.undo(after.clone()).unwrap();
    assert_eq!(restored, before);
    assert_eq!(history.redo(restored).unwrap(), after);
}

#[test]
fn layers_composite_visibility_and_ops() {
    use gridmark_core::document::MAX_LAYERS;
    let mut doc = Document::default();
    doc.fills.insert("s-0-0".into(), "#111111".into());
    assert_eq!(doc.layer_count(), 1);
    assert!(matches!(doc.visible_fills(), std::borrow::Cow::Borrowed(_)));

    // 上に追加したレイヤーの色が優先される
    assert!(doc.add_layer());
    assert_eq!(doc.active_layer, 1);
    assert!(doc.fills.is_empty());
    doc.fills.insert("s-0-0".into(), "#222222".into());
    doc.fills.insert("s-0-1".into(), "#222222".into());
    let v = doc.visible_fills();
    assert_eq!(v["s-0-0"], "#222222");
    assert_eq!(v.len(), 2);
    drop(v);

    // 上のレイヤーを隠すと下が見える
    assert!(doc.set_layer_visible(1, false));
    assert!(!doc.active_layer_visible());
    assert_eq!(doc.visible_fills()["s-0-0"], "#111111");
    assert!(doc.set_layer_visible(1, true));

    // 切り替えても内容は保持される
    assert!(doc.select_layer(0));
    assert_eq!(doc.fills["s-0-0"], "#111111");
    assert_eq!(doc.layer_fills(1)["s-0-1"], "#222222");

    // 上限
    assert!(doc.add_layer());
    assert_eq!(doc.layer_count(), MAX_LAYERS);
    assert!(!doc.add_layer());

    // JSON 往復で編集中のレイヤーも含めて復元される
    let restored = Document::from_json_str(&doc.to_json_pretty().unwrap()).unwrap();
    assert_eq!(restored, doc);

    // 順序変更と統合
    assert!(doc.remove_layer()); // 空の新レイヤーを削除 → レイヤー 2 (index 1) が編集中
    assert_eq!(doc.layer_count(), 2);
    assert!(doc.move_layer(-1));
    assert_eq!(doc.active_layer, 0);
    assert_eq!(doc.visible_fills()["s-0-0"], "#111111"); // 旧レイヤー1 が上になった
    assert!(doc.select_layer(1));
    assert!(doc.merge_layer_down());
    assert_eq!(doc.layer_count(), 1);
    assert_eq!(doc.fills["s-0-0"], "#111111");
    assert_eq!(doc.fills["s-0-1"], "#222222");
}

#[test]
fn layers_are_exported_and_old_json_still_loads() {
    let old = r##"{"grid":{"type":"square","density":4},"fills":{"s-0-0":"#ff0000"}}"##;
    let mut doc = Document::from_json_str(old).unwrap();
    assert!(doc.layers.is_empty());
    assert!(!doc.to_json_pretty().unwrap().contains("layers"));

    doc.add_layer();
    doc.fills.insert("s-3-3".into(), "#00ff00".into());
    let svg = render_svg(&doc);
    assert!(svg.contains("#ff0000") && svg.contains("#00ff00"));
    doc.set_layer_visible(0, false);
    let svg_hidden = render_svg(&doc);
    assert!(!svg_hidden.contains("#ff0000"));

    // 密度変更で全レイヤーが写し替えられる
    let from = generate_cells(&doc.grid);
    let base = doc.clone();
    doc.grid.density = 8;
    let to = generate_cells(&doc.grid);
    doc.remap_layers_from(&base, &from, &to);
    assert_eq!(doc.layer_fills(0).len(), 4);
    assert_eq!(doc.layer_fills(1).len(), 4);
}

#[test]
fn history_respects_memory_budget() {
    use gridmark_core::document::ApproxSize;
    // 1 件あたり約 100 セル分の塗り
    let make = |seed: usize| -> Fills {
        (0..100)
            .map(|i| (format!("s-{seed}-{i}"), "#112233".to_string()))
            .collect()
    };
    let one = make(0).approx_size();
    let mut history: History<Fills> = History::with_limits(100, one * 5 + one / 2);
    for seed in 0..20 {
        history.push(make(seed));
    }
    assert_eq!(history.undo_len(), 5, "メモリ上限で古い履歴が捨てられること");
    assert!(history.approx_bytes() <= one * 5 + one / 2);

    // Undo / Redo を往復しても合計量の計算が崩れないこと
    let mut current = make(99);
    for _ in 0..3 {
        current = history.undo(current).unwrap();
    }
    for _ in 0..3 {
        current = history.redo(current).unwrap();
    }
    assert_eq!(current, make(99));
    assert_eq!(history.undo_len(), 5);

    // 上限より大きい 1 件でも、直前の 1 件は必ず残すこと
    let mut tiny: History<Fills> = History::with_limits(100, 1);
    tiny.push(make(1));
    tiny.push(make(2));
    assert_eq!(tiny.undo_len(), 1);
    history.clear();
    assert_eq!(history.approx_bytes(), 0);
}

#[test]
fn recipe_or_unrelated_json_is_not_opened_as_empty_document() {
    let err = Document::from_json_str(r#"{"ops": [{"op": "clear"}]}"#).unwrap_err();
    assert!(err.to_string().contains("レシピ"), "{err}");
    assert!(Document::from_json_str(r#"[{"op": "clear"}]"#).is_err());
    let err = Document::from_json_str(r#"{"name": "x"}"#).unwrap_err();
    assert!(err.to_string().contains("保存ファイルではありません"), "{err}");
    // 保存ファイルの項目が 1 つでもあれば読む（古い形式・一部だけのファイル）
    assert!(Document::from_json_str(r#"{"fills": {}}"#).is_ok());
    let doc = Document::default();
    assert!(Document::from_json_str(&doc.to_json_pretty().unwrap()).is_ok());
}

/// 版 1（ガイド分割セルの ID が `g-`）の保存ファイルを開いても塗りが消えない。
#[test]
fn version1_guide_cell_fills_are_migrated() {
    use gridmark_core::arrangement::GuideShape;

    for (grid_type, guides_only) in [
        (GridType::Square, false),
        (GridType::Square, true),
        (GridType::Rings, false),
    ] {
        let mut doc = Document {
            guides_only,
            ..Document::default()
        };
        doc.grid.grid_type = grid_type;
        doc.grid.density = doc.grid.clamped_density();
        doc.guides.push(GuideShape::Circle {
            cx: 500.0,
            cy: 500.0,
            r: 200.0,
        });
        let cells = doc.generate_cells();
        for c in &cells {
            doc.fills.insert(c.id.clone(), "#112233".into());
        }
        doc.add_layer();
        for c in cells.iter().step_by(2) {
            doc.fills.insert(c.id.clone(), "#445566".into());
        }

        let v2 = doc.to_json_pretty().unwrap();
        assert!(v2.contains("\"guide-"), "{grid_type:?}");
        // 版 2 の往復では何も変わらない
        assert_eq!(Document::from_json_str(&v2).unwrap(), doc);

        // 版 1 相当に書き換えて読むと、全レイヤーの塗りが元どおりになる
        let v1 = v2
            .replace("\"version\": 2", "\"version\": 1")
            .replace("\"guide-", "\"g-");
        assert_ne!(v1, v2);
        assert_eq!(
            Document::from_json_str(&v1).unwrap(),
            doc,
            "{grid_type:?} guides_only={guides_only}"
        );
    }
}

/// 版 2 では、残っている「三つの輪」の塗り（`g-`）をガイド分割セルへ移さない。
#[test]
fn version2_ring_fills_are_not_moved_to_guide_cells() {
    use gridmark_core::arrangement::GuideShape;

    let mut doc = Document::default();
    doc.guides.push(GuideShape::Circle {
        cx: 500.0,
        cy: 500.0,
        r: 200.0,
    });
    let guide_id = doc
        .generate_cells()
        .into_iter()
        .find_map(|c| c.id.strip_prefix("guide-").map(str::to_string))
        .unwrap();
    doc.fills.insert(format!("g-{guide_id}"), "#112233".into());
    let restored = Document::from_json_str(&doc.to_json_pretty().unwrap()).unwrap();
    assert_eq!(restored, doc);
}
