use gridmark_core::document::{Document, Symmetry};
use gridmark_core::grids::GridType;
use gridmark_core::script::{
    GridContext, Recipe, apply_recipe, describe_document, normalize_color, render_text,
};

fn recipe(json: &str) -> Recipe {
    serde_json::from_str(json).expect("recipe json")
}

#[test]
fn parses_and_applies_basic_ops() {
    // 未知の op は読み込み時にエラーになる
    assert!(serde_json::from_str::<Recipe>(r#"{"ops":[{"op":"nope"}]}"#).is_err());

    let r = recipe(
        r##"{
          "grid": {"type": "square", "density": 8},
          "color": "#2dd4bf",
          "ops": [
            {"op": "rect", "from": [0, 0], "to": [0.25, 0.25]},
            {"op": "point", "at": [0.9, 0.9], "color": "#f00"},
            {"op": "line", "points": [[0.05, 0.6], [0.95, 0.6]], "color": "#111"},
            {"op": "point", "at": [0.06, 0.6], "erase": true}
          ]
        }"##,
    );
    let mut doc = Document::default();
    let report = apply_recipe(&mut doc, &r);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(report.ops_applied, 4);
    // 2x2 の矩形 + 1 点 + 8 マスの線 - 1 マス消去
    assert_eq!(doc.fills.get("s-0-0").map(String::as_str), Some("#2dd4bf"));
    assert_eq!(doc.fills.get("s-1-1").map(String::as_str), Some("#2dd4bf"));
    assert_eq!(doc.fills.get("s-7-7").map(String::as_str), Some("#ff0000"));
    assert_eq!(doc.fills.get("s-4-3").map(String::as_str), Some("#111111"));
    assert!(!doc.fills.contains_key("s-4-0"));
    assert_eq!(doc.fills.len(), 4 + 1 + 7);
}

#[test]
fn symmetry_text_and_render_round_trip() {
    let r = recipe(
        r###"{
          "grid": {"type": "square", "density": 6},
          "symmetry": "horizontal",
          "ops": [
            {"op": "text", "legend": {"#": "#000000", "o": "#ff8800"}, "rows": [
              "##....",
              "#o....",
              "......"
            ], "region": [0, 0, 1, 0.5]}
          ]
        }"###,
    );
    let mut doc = Document::default();
    let report = apply_recipe(&mut doc, &r);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(doc.symmetry, Symmetry::Horizontal);
    let ctx = GridContext::new(&doc.grid);
    let (rows, legend) = render_text(&doc, &ctx, 6, 6);
    assert_eq!(rows[0], "aa..aa");
    assert_eq!(rows[1], "ab..ba");
    assert_eq!(rows[2], "......");
    assert_eq!(legend.get(&'a').map(String::as_str), Some("#000000"));
    assert_eq!(legend.get(&'b').map(String::as_str), Some("#ff8800"));

    let text = describe_document(&doc, &ctx);
    assert!(
        text.contains("塗られたセル（表示中のレイヤーの合成）: 8"),
        "{text}"
    );
}

#[test]
fn warnings_do_not_abort_and_grid_change_carries() {
    let r = recipe(
        r##"{
          "grid": {"type": "square", "density": 4},
          "ops": [
            {"op": "color", "value": "blue"},
            {"op": "rect", "from": [0, 0], "to": [0.5, 0.5], "color": "#00f"},
            {"op": "select_layer", "index": 2},
            {"op": "grid", "density": 8},
            {"op": "add_layer", "name": "上"},
            {"op": "circle", "center": [0.75, 0.75], "radius": 0.1, "color": "#0f0"},
            {"op": "grid", "type": "hex", "carry": false},
            {"op": "grid", "density": 999}
          ]
        }"##,
    );
    let mut doc = Document::default();
    let report = apply_recipe(&mut doc, &r);
    assert_eq!(report.ops_applied, 8);
    assert_eq!(report.warnings.len(), 3, "{:?}", report.warnings);
    assert_eq!(doc.grid.grid_type, GridType::Hex);
    assert_eq!(doc.grid.density, gridmark_core::grids::GridParams::MAX_DENSITY);
    assert_eq!(doc.layer_count(), 2);
    assert_eq!(doc.layers[1].name, "上");
}

#[test]
fn all_grid_types_accept_shapes() {
    // サンバーストは扇形が描画領域の端まで届くため、小さな円の内側に入るマスが無い（仕様）
    for gt in GridType::ALL.into_iter().filter(|&gt| gt != GridType::Sunburst) {
        let mut doc = Document::default();
        let mut r = recipe(
            r##"{"ops":[{"op":"circle","center":[0.5,0.5],"radius":0.3,"color":"#123456"},
                        {"op":"bucket","at":[0.02,0.02],"color":"#abcdef"}]}"##,
        );
        r.grid = Some(gridmark_core::script::GridSpec {
            grid_type: Some(gt),
            density: Some(8),
        });
        let report = apply_recipe(&mut doc, &r);
        assert!(
            doc.fills.values().any(|c| c == "#123456"),
            "{gt:?} {:?}",
            report.warnings
        );
    }
}

#[test]
fn color_normalization() {
    assert_eq!(normalize_color("#ABC").as_deref(), Some("#aabbcc"));
    assert_eq!(normalize_color("12ab34").as_deref(), Some("#12ab34"));
    assert_eq!(normalize_color("red"), None);
    assert_eq!(normalize_color("#12345"), None);
}

#[test]
fn reads_recipe_from_ai_reply() {
    let reply = "はい、作りました。\n\n```json\n{\"color\": \"#ff0000\", \"ops\": [{\"op\": \"clear\"}]}\n```\n\nいかがでしょう。";
    let r = Recipe::from_ai_text(reply).unwrap();
    assert_eq!(r.color.as_deref(), Some("#ff0000"));
    assert_eq!(r.ops.len(), 1);

    // コードブロックなしで前後に文章がある場合
    let r = Recipe::from_ai_text("こちらです: [{\"op\": \"clear\"}] 以上").unwrap();
    assert_eq!(r.ops.len(), 1);

    // 素の JSON
    assert!(Recipe::from_ai_text("{\"ops\": []}").is_ok());

    // 書式の誤りは原因が分かるエラーにする
    let err = Recipe::from_ai_text("```json\n{\"ops\": [{\"op\": \"nope\"}]}\n```").unwrap_err();
    assert!(err.contains("nope"), "{err}");
    assert!(Recipe::from_ai_text("JSON はありません").is_err());
}

/// 説明書の JSON の例がすべて正しく読めること（説明書と実装のずれを防ぐ）。
#[test]
fn guide_examples_parse() {
    use gridmark_core::script::Op;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
    for name in [
        "ai-guide.md",
        "ai-chat-prompt.md",
        "../README.md",
        "../README.en.md",
    ] {
        let text = std::fs::read_to_string(root.join(name))
            .unwrap()
            .replace("\r\n", "\n");
        let mut count = 0;
        for block in text.split("```json\n").skip(1) {
            let json = block.split("```").next().unwrap();
            // MCP クライアントの設定例はレシピではない
            if json.contains("\"mcpServers\"") || json.contains("\"servers\"") {
                continue;
            }
            let value: serde_json::Value =
                serde_json::from_str(json).unwrap_or_else(|e| panic!("{name}: {e}\n{json}"));
            if value.get("op").is_some() {
                serde_json::from_value::<Op>(value).unwrap_or_else(|e| panic!("{name}: {e}"));
            } else {
                let r = Recipe::from_value(value).unwrap_or_else(|e| panic!("{name}: {e}"));
                let mut doc = Document::default();
                let report = apply_recipe(&mut doc, &r);
                assert!(report.warnings.is_empty(), "{name}: {:?}", report.warnings);
                assert!(!doc.fills.is_empty(), "{name}: 何も塗られない例\n{json}");
            }
            count += 1;
        }
        assert!(count >= 1, "{name}: {count}");
    }
    // 作例のレシピ（アプリのギャラリーにも入っている）も警告なしで塗れる
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/recipes");
    for entry in std::fs::read_dir(examples).unwrap() {
        let path = entry.unwrap().path();
        let r = Recipe::from_json_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut doc = Document::default();
        let report = apply_recipe(&mut doc, &r);
        assert!(report.warnings.is_empty(), "{path:?}: {:?}", report.warnings);
        assert!(!doc.fills.is_empty(), "{path:?}");
    }
}

/// レシピの grid は type・density のどちらか片方だけでもよい（AI がよく省略するため）。
#[test]
fn recipe_grid_accepts_partial_spec() {
    let mut doc = Document::default();
    let r = Recipe::from_json_str(r#"{"grid": {"type": "hex"}, "ops": [{"op": "point", "at": [0.5, 0.5]}]}"#).unwrap();
    assert!(apply_recipe(&mut doc, &r).warnings.is_empty());
    assert_eq!(doc.grid.grid_type, GridType::Hex);
    assert_eq!(doc.grid.density, 8);
    let r = Recipe::from_json_str(r#"{"grid": {"density": 20}, "ops": []}"#).unwrap();
    apply_recipe(&mut doc, &r);
    assert_eq!((doc.grid.grid_type, doc.grid.density), (GridType::Hex, 20));
}

#[test]
fn recipe_requires_ops_and_reports_unknown_keys() {
    // ops がない（別のキーで包んだ）レシピは、黙って何もしないのではなくエラーにする
    let err = Recipe::from_json_str(r#"{"recipe": {"ops": []}}"#).unwrap_err();
    assert!(err.contains("ops がありません") && err.contains("recipe"), "{err}");
    assert!(Recipe::from_json_str("{}").is_err());
    // 配列だけのレシピは今まで通り受け付ける
    assert!(Recipe::from_json_str(r#"[{"op": "clear"}]"#).is_ok());

    // 綴り間違いなどの不明な項目は、無視したことを警告で知らせる
    let r = Recipe::from_json_str(
        r##"{"grid": {"type": "square", "density": 8, "densty": 8}, "colour": "#f00",
             "ops": [{"op": "rect", "from": [0, 0], "to": [0.5, 0.5], "colour": "#f00"},
                     {"op": "clear", "all": true},
                     {"op": "text", "rows": ["#"], "color": "#000"}]}"##,
    )
    .unwrap();
    let mut doc = Document::default();
    let report = apply_recipe(&mut doc, &r);
    let w = report.warnings.join("\n");
    assert!(w.contains("\"colour\" は無視しました（使えるのは grid"), "{w}");
    assert!(w.contains("grid: 不明な項目 \"densty\""), "{w}");
    assert!(w.contains("ops[0] rect: 不明な項目 \"colour\""), "{w}");
    assert!(w.contains("ops[1] clear: 不明な項目 \"all\" は無視しました（この操作に項目はありません）"), "{w}");
    assert!(w.contains("ops[2] text: 不明な項目 \"color\""), "{w}");
    // 正しいレシピには余計な警告を出さない
    let ok = Recipe::from_json_str(
        r##"{"grid": {"type": "hex", "density": 8}, "symmetry": "none", "background": "white", "color": "#000",
             "ops": [{"op": "point", "at": [0.5, 0.5], "size": 2, "color": "#f00", "erase": false},
                     {"op": "grid", "type": "square", "density": 8, "carry": false},
                     {"op": "transform", "region": [0, 0, 1, 1], "action": "move", "dx": 0.1, "dy": 0, "copy": true},
                     {"op": "layer_visible", "index": 0, "visible": true}]}"##,
    )
    .unwrap();
    assert!(ok.notes.is_empty(), "{:?}", ok.notes);
}

/// AI が書きがちな誤り: コメント・末尾のカンマは取り除いて読み、"type" と書いた操作は原因を示す。
#[test]
fn recipe_tolerates_comments_and_explains_common_mistakes() {
    let text = "{\n  // 盾のマーク\n  \"color\": \"#1e3a8a\", /* 紺 */\n  \"ops\": [\n    {\"op\": \"rect\", \"from\": [0, 0], \"to\": [0.5, 0.5],},\n    {\"op\": \"text\", \"rows\": [\"#//#\"], \"legend\": {\"#\": \"#ff0000\"}},\n  ],\n}";
    let r = Recipe::from_ai_text(text).unwrap();
    assert_eq!(r.ops.len(), 2);
    assert!(r.notes[0].contains("コメント"), "{:?}", r.notes);
    // 文字列の中の // は消さない
    match &r.ops[1] {
        gridmark_core::script::Op::Text { rows, .. } => assert_eq!(rows[0], "#//#"),
        other => panic!("{other:?}"),
    }
    let mut doc = Document::default();
    assert!(!apply_recipe(&mut doc, &r).warnings.is_empty());
    assert!(!doc.fills.is_empty());

    let err = Recipe::from_json_str(r#"{"ops": [{"type": "rect", "from": [0, 0], "to": [1, 1]}]}"#)
        .unwrap_err();
    assert!(err.contains("\"type\" ではなく \"op\""), "{err}");
    // 正しい JSON には注意を付けない
    assert!(Recipe::from_json_str(r#"{"ops": [{"op": "clear"}]}"#).unwrap().notes.is_empty());
}

#[test]
fn recipe_export_options_and_clear_corner_overrides() {
    use gridmark_core::export_common::{CornerStyle, CornerTarget};

    let json = r#"{
        "grid": {"type": "square", "density": 8},
        "export": {"corner": 0.45, "corner_style": "chamfer", "corner_target": "outer", "gap": 0.1, "trim": true},
        "ops": [
            {"op": "rect", "from": [0.2, 0.2], "to": [0.8, 0.8]},
            {"op": "export", "corner": 1.25, "corner_style": "round", "layer_groups": true}
        ]
    }"#;
    let recipe = Recipe::from_json_str(json).unwrap();
    assert!(recipe.notes.is_empty(), "{:?}", recipe.notes);
    let mut doc = Document::default();
    let report = apply_recipe(&mut doc, &recipe);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert!((doc.export.corner - 1.25).abs() < 1e-9);
    assert_eq!(doc.export.corner_style, CornerStyle::Round);
    assert_eq!(doc.export.corner_target, CornerTarget::Outer);
    assert!((doc.export.gap - 0.1).abs() < 1e-9);
    assert!(doc.export.trim);
    assert!(doc.export.layer_groups);

    // clear で corner_overrides もクリアされる
    doc.set_corner_override([250.0, 250.0], 0.8, None, 125.0);
    assert_eq!(doc.corner_overrides.len(), 1);
    let clear = Recipe::from_json_str(r#"{"ops": [{"op": "clear"}]}"#).unwrap();
    apply_recipe(&mut doc, &clear);
    assert!(doc.corner_overrides.is_empty());
}

#[test]
fn transform_flip_with_shift_and_guides_only_bucket() {
    // 1. flip_h + copy + dx 併用で元を残しつつ右へ反転複製される
    let json = r##"{
        "grid": {"type": "square", "density": 16},
        "ops": [
            {"op": "rect", "from": [0.12, 0.12], "to": [0.18, 0.5], "color": "#1e3a5f"},
            {"op": "transform", "region": [0.06, 0.06, 0.44, 0.56], "action": "flip_h", "copy": true, "dx": 0.5}
        ]
    }"##;
    let mut doc = Document::default();
    apply_recipe(&mut doc, &Recipe::from_json_str(json).unwrap());
    // 左側（col 2）と右側（col 10〜13 付近）の両方に塗りが存在する
    assert!(doc.fills.keys().any(|k| k.ends_with("-2")));
    assert!(doc.fills.keys().any(|k| k.ends_with("-10") || k.ends_with("-11") || k.ends_with("-12") || k.ends_with("-13")));

    // 2. guides_only の bucket は隣接する未塗り領域へ溢れず該当領域だけ塗る
    let guide_bucket = r##"{
        "guides_only": true,
        "guides": [
            {"kind": "circle", "center": [0.38, 0.5], "radius": 0.28},
            {"kind": "circle", "center": [0.62, 0.5], "radius": 0.28}
        ],
        "ops": [
            {"op": "bucket", "at": [0.2, 0.5], "color": "#0f766e"},
            {"op": "bucket", "at": [0.5, 0.5], "color": "#f97316"},
            {"op": "bucket", "at": [0.8, 0.5], "color": "#1e3a5f"}
        ]
    }"##;
    let mut doc2 = Document::default();
    apply_recipe(&mut doc2, &Recipe::from_json_str(guide_bucket).unwrap());
    assert_eq!(doc2.fills.len(), 3, "3領域のみが色分けされ外側は塗られない");
}

#[test]
fn describe_includes_export_and_guides_and_warnings_fire() {
    use gridmark_core::script::summary_text;

    // 1. guides_only: true かつ guides が空のとき警告が出る
    let empty_guides = r##"{
        "guides_only": true,
        "guides": [],
        "ops": [{"op": "point", "at": [0.5, 0.5], "color": "#dc2626"}]
    }"##;
    let mut doc = Document::default();
    let rep = apply_recipe(&mut doc, &Recipe::from_json_str(empty_guides).unwrap());
    assert!(
        rep.warnings.iter().any(|w| w.contains("guides_only")),
        "空ガイド warning が必要: {:?}",
        rep.warnings
    );
    let text = summary_text(&doc, 0);
    assert!(text.contains("作図ガイド: 0 件（ガイドのみモード）"), "{text}");

    // 2. merge_same_color: false かつ smooth_mode: curve のとき警告＆書き出し設定出力
    let nomerge_smooth = r##"{
        "export": {
            "merge_same_color": false,
            "smooth_mode": "curve",
            "smooth_scope": "all",
            "smooth_strength": 0.6,
            "corner": 0.25,
            "gap": 0.05,
            "trim": true,
            "padding": 0.15
        },
        "ops": [{"op": "point", "at": [0.5, 0.5], "color": "#0f766e"}]
    }"##;
    let mut doc2 = Document::default();
    let rep2 = apply_recipe(&mut doc2, &Recipe::from_json_str(nomerge_smooth).unwrap());
    assert!(
        rep2.warnings.iter().any(|w| w.contains("merge_same_color")),
        "非結合スムージング warning が必要: {:?}",
        rep2.warnings
    );
    let text2 = summary_text(&doc2, 0);
    assert!(text2.contains("書き出し設定:"), "{text2}");
    assert!(text2.contains("結合=オフ"), "{text2}");
    assert!(text2.contains("外殻=curve(all, 60%)"), "{text2}");
    assert!(text2.contains("角丸=25%"), "{text2}");
    assert!(text2.contains("隙間=5%"), "{text2}");
    assert!(text2.contains("トリム(余白15%)"), "{text2}");
}

#[test]
fn recipe_palette_names_colors_once() {
    let mut doc = Document::default();
    let recipe = Recipe::from_json_str(
        r##"{
            "palette": {"main": "#1e3a8a", "accent": "#facc15"},
            "color": "$main",
            "ops": [
                {"op": "rect", "from": [0, 0], "to": [1, 1]},
                {"op": "point", "at": [0.5, 0.5], "color": "$accent"},
                {"op": "text", "rows": ["$a"], "legend": {"$": "$accent", "a": "$main"}, "region": [0, 0, 0.25, 0.125]}
            ]
        }"##,
    )
    .unwrap();
    assert!(recipe.notes.is_empty(), "{:?}", recipe.notes);
    let report = apply_recipe(&mut doc, &recipe);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let mut used: Vec<String> = doc.fills.values().cloned().collect();
    used.sort();
    used.dedup();
    assert_eq!(used, ["#1e3a8a", "#facc15"]);

    // 定義していない名前・palette なしの参照・palette の形の誤りはエラーで知らせる
    let e = Recipe::from_json_str(r##"{"palette": {"main": "#000"}, "ops": [{"op": "color", "value": "$mian"}]}"##)
        .unwrap_err();
    assert!(e.contains("$mian") && e.contains("$main"), "{e}");
    let e = Recipe::from_json_str(r#"{"ops": [{"op": "color", "value": "$main"}]}"#).unwrap_err();
    assert!(e.contains("palette がありません"), "{e}");
    assert!(Recipe::from_json_str(r##"{"palette": ["#000"], "ops": []}"##).is_err());
}
