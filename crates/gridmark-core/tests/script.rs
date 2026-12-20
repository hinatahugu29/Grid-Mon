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
            {"op": "grid", "density": 99}
          ]
        }"##,
    );
    let mut doc = Document::default();
    let report = apply_recipe(&mut doc, &r);
    assert_eq!(report.ops_applied, 8);
    assert_eq!(report.warnings.len(), 3, "{:?}", report.warnings);
    assert_eq!(doc.grid.grid_type, GridType::Hex);
    assert_eq!(doc.grid.density, 24);
    assert_eq!(doc.layer_count(), 2);
    assert_eq!(doc.layers[1].name, "上");
}

#[test]
fn all_grid_types_accept_shapes() {
    for gt in GridType::ALL {
        let mut doc = Document::default();
        let mut r = recipe(
            r##"{"ops":[{"op":"circle","center":[0.5,0.5],"radius":0.3,"color":"#123456"},
                        {"op":"bucket","at":[0.02,0.02],"color":"#abcdef"}]}"##,
        );
        r.grid = Some(gridmark_core::grids::GridParams {
            grid_type: gt,
            density: 8,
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
