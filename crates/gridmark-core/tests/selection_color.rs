use gridmark_core::color::{
    ColorVariation, apply_variation, harmony_suggestions, hsl_to_rgb, rgb_to_hsl,
};
use gridmark_core::document::{Document, Fills};
use gridmark_core::export_common::{ExportOptions, PathCmd, contour_path};
use gridmark_core::export_png::render_png_bytes_with_options;
use gridmark_core::export_svg::render_svg_from_cells_with_options;
use gridmark_core::geometry::SpatialIndex;
use gridmark_core::grids::{Cell, GridParams, GridType, generate_cells};
use gridmark_core::selection::{
    SelectionTransform, copy_selection, erase_selection, paste_clipboard, select_in_rect,
    transform_selection,
};

fn setup() -> (Vec<Cell>, SpatialIndex) {
    let cells = generate_cells(&GridParams {
        grid_type: GridType::Square,
        density: 8,
    });
    let spatial = SpatialIndex::build(&cells, 1000.0, 1000.0, 16);
    (cells, spatial)
}

fn idx_of(cells: &[Cell], id: &str) -> usize {
    cells.iter().position(|c| c.id == id).unwrap()
}

fn center(r: f64, c: f64) -> [f64; 2] {
    [40.0 + 115.0 * (c + 0.5), 40.0 + 115.0 * (r + 0.5)]
}

fn filled_ids(fills: &Fills) -> Vec<String> {
    let mut v: Vec<String> = fills.keys().cloned().collect();
    v.sort();
    v
}

#[test]
fn rect_selection_and_translate_move_and_duplicate() {
    let (cells, spatial) = setup();
    let mut fills = Fills::new();
    fills.insert("s-0-0".into(), "#ff0000".into());
    fills.insert("s-0-1".into(), "#00ff00".into());
    fills.insert("s-5-5".into(), "#0000ff".into()); // 移動先と無関係

    let sel = select_in_rect(&cells, &spatial, center(0.0, 0.0), center(1.0, 1.0));
    assert_eq!(sel.len(), 4);

    let (moved, new_sel) = transform_selection(
        &cells,
        &spatial,
        &fills,
        &sel,
        SelectionTransform::Translate(115.0 * 2.0, 115.0),
        false,
    );
    assert_eq!(filled_ids(&moved), vec!["s-1-2", "s-1-3", "s-5-5"]);
    assert_eq!(moved["s-1-2"], "#ff0000");
    assert_eq!(new_sel.len(), 4);

    let (dup, _) = transform_selection(
        &cells,
        &spatial,
        &fills,
        &sel,
        SelectionTransform::Translate(0.0, 115.0 * 3.0),
        true,
    );
    assert_eq!(
        filled_ids(&dup),
        vec!["s-0-0", "s-0-1", "s-3-0", "s-3-1", "s-5-5"]
    );
}

#[test]
fn flip_and_rotate_selection() {
    let (cells, spatial) = setup();
    let mut fills = Fills::new();
    // 3x3 の選択範囲 (0..2, 0..2) の左上だけ塗る
    fills.insert("s-0-0".into(), "#ff0000".into());
    let sel = select_in_rect(&cells, &spatial, center(0.0, 0.0), center(2.0, 2.0));
    assert_eq!(sel.len(), 9);

    let run = |tf| transform_selection(&cells, &spatial, &fills, &sel, tf, false).0;
    assert_eq!(
        filled_ids(&run(SelectionTransform::FlipHorizontal)),
        vec!["s-0-2"]
    );
    assert_eq!(
        filled_ids(&run(SelectionTransform::FlipVertical)),
        vec!["s-2-0"]
    );
    assert_eq!(
        filled_ids(&run(SelectionTransform::RotateCw)),
        vec!["s-0-2"]
    );
    assert_eq!(
        filled_ids(&run(SelectionTransform::RotateCcw)),
        vec!["s-2-0"]
    );

    // 偶数×奇数の選択でも回転で形が崩れない（2 セルの横棒 → 縦棒）
    let mut bar = Fills::new();
    bar.insert("s-4-4".into(), "#000000".into());
    bar.insert("s-4-5".into(), "#000000".into());
    let bar_sel = vec![idx_of(&cells, "s-4-4"), idx_of(&cells, "s-4-5")];
    let (rot, _) = transform_selection(
        &cells,
        &spatial,
        &bar,
        &bar_sel,
        SelectionTransform::RotateCw,
        false,
    );
    assert_eq!(rot.len(), 2);
    let ids = filled_ids(&rot);
    let col = |id: &str| id.rsplit('-').next().unwrap().to_string();
    assert_eq!(col(&ids[0]), col(&ids[1]), "{ids:?}");
}

#[test]
fn copy_paste_and_erase_selection() {
    let (cells, spatial) = setup();
    let mut fills = Fills::new();
    fills.insert("s-2-2".into(), "#123456".into());
    let sel = vec![idx_of(&cells, "s-2-2"), idx_of(&cells, "s-2-3")];
    let clip = copy_selection(&cells, &fills, &sel);
    assert_eq!(clip.points.len(), 2);
    assert_eq!(clip.colored.len(), 1);

    let mut erased = fills.clone();
    assert!(erase_selection(&cells, &mut erased, &sel));
    assert!(erased.is_empty());

    let (pasted, pasted_sel) = paste_clipboard(&cells, &spatial, &erased, &clip);
    assert_eq!(pasted, fills);
    assert_eq!(pasted_sel.len(), 2);

    // 密度の違うグリッドへも幾何的に貼り付けられる
    let fine = generate_cells(&GridParams {
        grid_type: GridType::Square,
        density: 16,
    });
    let fine_spatial = SpatialIndex::build(&fine, 1000.0, 1000.0, 16);
    let (fine_fills, _) = paste_clipboard(&fine, &fine_spatial, &Fills::new(), &clip);
    assert_eq!(fine_fills.len(), 1);
}

#[test]
fn hsl_roundtrip_and_harmony() {
    for rgb in [[45u8, 212, 191], [255, 0, 0], [12, 34, 56], [200, 200, 200]] {
        let back = hsl_to_rgb(rgb_to_hsl(rgb));
        for k in 0..3 {
            assert!(
                (back[k] as i32 - rgb[k] as i32).abs() <= 1,
                "{rgb:?} -> {back:?}"
            );
        }
    }
    let red = [255, 0, 0];
    let suggestions = harmony_suggestions(red);
    assert_eq!(suggestions[0].1, [0, 255, 255]); // 補色はシアン
    assert!(suggestions.iter().all(|(label, _)| !label.is_empty()));
}

#[test]
fn variations_only_touch_current_grid() {
    let (cells, _) = setup();
    let mut fills = Fills::new();
    fills.insert("s-0-0".into(), "#ff0000".into());
    fills.insert("h-0-0".into(), "#ff0000".into());
    let inv = apply_variation(&fills, &cells, ColorVariation::Invert);
    assert_eq!(inv["s-0-0"], "#00ffff");
    assert_eq!(inv["h-0-0"], "#ff0000");
    let gray = apply_variation(&fills, &cells, ColorVariation::Grayscale);
    assert_eq!(gray["s-0-0"], "#363636");
}

#[test]
fn rounded_corners_emit_curves_in_svg_and_png() {
    let square = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
    let cmds = contour_path(&square, 20.0);
    assert_eq!(
        cmds.iter()
            .filter(|c| matches!(c, PathCmd::CubicTo(..)))
            .count(),
        4
    );
    // 半径が辺の半分を超えても、辺の中点で止まる
    if let PathCmd::MoveTo(p) = contour_path(&square, 500.0)[0] {
        assert_eq!(p, [0.0, 50.0]);
    } else {
        panic!("先頭は MoveTo");
    }

    let (cells, _) = setup();
    let mut doc = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 8,
        },
        ..Document::default()
    };
    doc.fills.insert("s-1-1".into(), "#ff0000".into());
    let opts = ExportOptions {
        corner: 0.3,
        ..ExportOptions::default()
    };
    for merge in [true, false] {
        let svg = render_svg_from_cells_with_options(
            &doc,
            &cells,
            ExportOptions {
                merge_same_color: merge,
                ..opts
            },
        );
        assert_eq!(svg.matches('C').count(), 4, "{svg}");
    }
    let png = render_png_bytes_with_options(&doc, &cells, 64, &opts).unwrap();
    assert_eq!(&png[0..4], &[137, 80, 78, 71]);
}
