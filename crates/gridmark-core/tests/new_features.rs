use std::time::Instant;

use gridmark_core::CANVAS_SIZE;
use gridmark_core::document::{Document, Fills, Symmetry};
use gridmark_core::export_common::ExportOptions;
use gridmark_core::export_png::render_rgba_premultiplied_with_options;
use gridmark_core::generate::{GenerateOptions, generate_random_mark};
use gridmark_core::geometry::{SpatialIndex, build_adjacency, build_cell_meshes};
use gridmark_core::grids::{GridParams, GridType, generate_cells};
use gridmark_core::trace::{TraceOptions, trace_rgba_to_fills};

#[test]
fn high_density_generation_and_spatial_index_work() {
    // 最大密度 256（Square: 65,536 セル）の生成・メッシュ・空間インデックス・当たり判定・隣接
    let params = GridParams {
        grid_type: GridType::Square,
        density: GridParams::MAX_DENSITY,
    };
    let t0 = Instant::now();
    let cells = generate_cells(&params);
    let meshes = build_cell_meshes(&cells);
    let dim = SpatialIndex::recommended_dim(cells.len());
    let spatial = SpatialIndex::build(&cells, CANVAS_SIZE, CANVAS_SIZE, dim);
    let elapsed = t0.elapsed();

    assert_eq!(cells.len(), (256 * 256) as usize);
    assert_eq!(meshes.len(), cells.len());
    assert!(spatial.hit_test([500.0, 500.0], &cells).is_some());
    // 四角格子の隣接: 内側 4、辺 3、角 2
    let adj = gridmark_core::geometry::build_adjacency(&cells);
    let total: usize = adj.iter().map(Vec::len).sum();
    assert_eq!(total, 4 * 256 * 255);
    eprintln!(
        "Square density=256 ({} cells, spatial_dim={}): build={:?}",
        cells.len(),
        dim,
        elapsed
    );

    // 全グリッド種別で高解像度（密度 64）が問題なく生成できること
    for gt in GridType::ALL {
        let p = GridParams {
            grid_type: gt,
            density: 64,
        };
        let cs = generate_cells(&p);
        assert!(!cs.is_empty(), "{gt:?} density=64 should generate cells");
    }
}

#[test]
fn remap_layers_keep_source_preserves_all_layers() {
    let mut doc = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 6,
        },
        ..Default::default()
    };
    let sq_cells = generate_cells(&doc.grid);
    // レイヤー 0 に中心付近を塗る
    doc.fills.insert("s-2-2".to_string(), "#ff0000".to_string());
    doc.fills.insert("s-2-3".to_string(), "#ff0000".to_string());
    doc.fills.insert("s-3-2".to_string(), "#ff0000".to_string());
    doc.fills.insert("s-3-3".to_string(), "#ff0000".to_string());

    // レイヤー 1 を追加して左上を塗る
    assert!(doc.add_layer());
    doc.fills.insert("s-0-0".to_string(), "#00ff00".to_string());
    doc.fills.insert("s-0-1".to_string(), "#00ff00".to_string());
    doc.fills.insert("s-1-0".to_string(), "#00ff00".to_string());
    doc.fills.insert("s-1-1".to_string(), "#00ff00".to_string());

    // 六角形グリッドへ全レイヤー写し替え
    let hex_params = GridParams {
        grid_type: GridType::Hex,
        density: 6,
    };
    let hex_cells = generate_cells(&hex_params);
    assert!(doc.remap_layers_keep_source(&sq_cells, &hex_cells));

    // 編集中レイヤー（1）も非アクティブレイヤー（0）も、元の四角の塗りを保持しつつ六角形へ写っている
    let l1_has_sq = doc.fills.contains_key("s-0-0");
    let l1_has_hex = hex_cells.iter().any(|c| doc.fills.contains_key(&c.id));
    assert!(l1_has_sq && l1_has_hex);

    let l0_fills = doc.layer_fills(0);
    let l0_has_sq = l0_fills.contains_key("s-2-2");
    let l0_has_hex = hex_cells.iter().any(|c| l0_fills.contains_key(&c.id));
    assert!(l0_has_sq && l0_has_hex);
}

#[test]
fn trace_rgba_to_fills_handles_quantization_white_bg_and_palette() {
    let params = GridParams {
        grid_type: GridType::Square,
        density: 4,
    };
    let cells = generate_cells(&params);

    // 4x4 の RGBA 画像を作成：左半分が赤、右上1/4が白、右下1/4が青
    let (w, h) = (8u32, 8u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            let pixel = if x < 4 {
                [220, 30, 30, 255] // 赤
            } else if y < 4 {
                [255, 255, 255, 255] // 白背景
            } else {
                [30, 60, 220, 255] // 青
            };
            rgba[idx..idx + 4].copy_from_slice(&pixel);
        }
    }

    // 1. 白背景除外＋2色減色
    let opts = TraceOptions {
        max_colors: 2,
        alpha_threshold: 128,
        ignore_white_bg: true,
        palette: None,
        ..TraceOptions::default()
    };
    let fills = trace_rgba_to_fills(&rgba, w, h, &cells, &Fills::new(), &opts);
    // 左半分 (8セル) + 右下 (4セル) = 12セルが塗られ、右上の白 (4セル) は除外
    assert_eq!(fills.len(), 12);
    assert!(!fills.contains_key("s-0-3"));
    assert!(fills.contains_key("s-0-0"));
    assert!(fills.contains_key("s-3-3"));

    // 2. パレットスナップ
    let opts_pal = TraceOptions {
        max_colors: 0,
        alpha_threshold: 128,
        ignore_white_bg: true,
        palette: Some(vec![[255, 0, 0], [0, 0, 255]]),
        ..TraceOptions::default()
    };
    let fills_pal = trace_rgba_to_fills(&rgba, w, h, &cells, &Fills::new(), &opts_pal);
    assert_eq!(fills_pal.get("s-0-0").map(String::as_str), Some("#ff0000"));
    assert_eq!(fills_pal.get("s-3-3").map(String::as_str), Some("#0000ff"));
}

#[test]
fn generate_random_mark_is_deterministic_and_uses_palette() {
    let params = GridParams {
        grid_type: GridType::Square,
        density: 10,
    };
    let cells = generate_cells(&params);
    let spatial = SpatialIndex::build(
        &cells,
        CANVAS_SIZE,
        CANVAS_SIZE,
        SpatialIndex::recommended_dim(cells.len()),
    );
    let adjacency = build_adjacency(&cells);

    let opts1 = GenerateOptions {
        seed: 42,
        colors: vec!["#2dd4bf".to_string(), "#6366f1".to_string()],
        fill_ratio: 0.35,
    };
    let a = generate_random_mark(&cells, &spatial, &adjacency, Symmetry::Both, &opts1);
    let b = generate_random_mark(&cells, &spatial, &adjacency, Symmetry::Both, &opts1);
    assert_eq!(a, b);
    assert!(!a.is_empty());
    for hex in a.values() {
        assert!(opts1.colors.contains(hex));
    }

    let opts2 = GenerateOptions { seed: 43, ..opts1 };
    let c = generate_random_mark(&cells, &spatial, &adjacency, Symmetry::Both, &opts2);
    assert_ne!(a, c);
}

#[test]
fn render_rgba_premultiplied_returns_valid_buffer() {
    let mut doc = Document::default();
    doc.fills.insert("s-3-3".to_string(), "#2dd4bf".to_string());
    let cells = generate_cells(&doc.grid);
    let opts = ExportOptions {
        trim: true,
        corner: 0.25,
        gap: 0.1,
        ..ExportOptions::default()
    };
    let (side, rgba) = render_rgba_premultiplied_with_options(&doc, &cells, 128, &opts).unwrap();
    assert_eq!(side, 128);
    assert_eq!(rgba.len(), 128 * 128 * 4);
    assert!(rgba.iter().any(|&b| b > 0));
}

/// 白背景の画像をトレースしても、形の縁のマスに白と混ざった中間色が付かない
/// （画像生成 AI の絵は白背景が多いため。以前は縁に淡い色の輪郭が出て、減色の色数も取られていた）。
#[test]
fn trace_white_background_leaves_no_blended_edge_colors() {
    let (w, h) = (300u32, 300u32);
    let navy = [30u8, 58, 138];
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f64 - 150.0, y as f64 - 150.0);
            let px = if dx * dx + dy * dy <= 100.0 * 100.0 { navy } else { [255, 255, 255] };
            rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
    }
    for gt in [GridType::Square, GridType::Hex, GridType::Tri] {
        let cells = generate_cells(&GridParams { grid_type: gt, density: 16 });
        for max_colors in [0, 4] {
            let opts = TraceOptions {
                max_colors,
                ..TraceOptions::default()
            };
            let fills = trace_rgba_to_fills(&rgba, w, h, &cells, &Fills::new(), &opts);
            assert!(!fills.is_empty(), "{gt:?}");
            assert!(
                fills.values().all(|c| c == "#1e3a8a"),
                "{gt:?} colors={max_colors}: {:?}",
                fills.values().collect::<std::collections::BTreeSet<_>>()
            );
        }
    }
}

#[test]
fn trace_oklab_roundtrip_and_scale_offset() {
    use gridmark_core::trace::{oklab_to_srgb, srgb_to_oklab};

    // Oklab 往復変換の精度検証（誤差 ±1 以内）
    for rgb in [
        [0, 0, 0],
        [255, 255, 255],
        [255, 0, 0],
        [0, 255, 0],
        [0, 0, 255],
        [45, 212, 191],
        [30, 58, 138],
        [250, 204, 21],
    ] {
        let back = oklab_to_srgb(srgb_to_oklab(rgb));
        for ch in 0..3 {
            assert!(
                rgb[ch].abs_diff(back[ch]) <= 1,
                "rgb={rgb:?} back={back:?}"
            );
        }
    }

    // 全面緑の画像を scale=0.5, offset_x=0.25 で右半分中央へずらすと、左端セルは塗られず右寄りセルが塗られる
    let (w, h) = (40u32, 40u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..(w * h) {
        rgba.extend_from_slice(&[16, 185, 129, 255]);
    }
    let cells = generate_cells(&GridParams {
        grid_type: GridType::Square,
        density: 4,
    });
    let opts = TraceOptions {
        max_colors: 0,
        scale: 0.5,
        offset_x: 0.25,
        offset_y: 0.0,
        ..TraceOptions::default()
    };
    let fills = trace_rgba_to_fills(&rgba, w, h, &cells, &Fills::new(), &opts);
    assert!(!fills.contains_key("s-1-0"), "左端は範囲外");
    assert!(fills.contains_key("s-1-2") && fills.contains_key("s-1-3"), "右半分の中央が塗られる");
}

#[test]
fn logo_kit_writes_color_and_monochrome_variants() {
    use gridmark_core::export_kit::{export_logo_kit, monochrome};

    let mut doc = Document {
        grid: GridParams {
            grid_type: GridType::Square,
            density: 4,
        },
        ..Default::default()
    };
    let cells = generate_cells(&doc.grid);
    doc.fills.insert(cells[0].id.clone(), "#ff0000".into());
    doc.fills.insert(cells[5].id.clone(), "#00ff00".into());
    doc.add_layer();
    doc.fills.insert(cells[10].id.clone(), "#0000ff".into());

    // 単色化: レイヤーを重ねて 1 枚にし、暗い側の色（赤・青）だけをインクにして明るい緑は抜く
    let mono = monochrome(&doc, "#000000");
    assert!(mono.layers.is_empty());
    assert_eq!(mono.fills.len(), 2);
    assert!(mono.fills.values().all(|c| c == "#000000"));
    assert!(!mono.fills.contains_key(&cells[5].id));

    // 明るさがほぼ同じ色だけなら、すべてインクにする
    let mut flat = Document {
        grid: doc.grid.clone(),
        ..Default::default()
    };
    flat.fills.insert(cells[0].id.clone(), "#1e3a8a".into());
    flat.fills.insert(cells[1].id.clone(), "#1e4a8a".into());
    assert_eq!(monochrome(&flat, "#ffffff").fills.len(), 2);

    let dir = std::env::temp_dir().join(format!("gridmon-kit-{}", std::process::id()));
    let files = export_logo_kit(&doc, &cells, &ExportOptions::default(), 64, &dir).unwrap();
    assert_eq!(
        files,
        [
            "logo-color.svg",
            "logo-color.png",
            "logo-color-on-white.png",
            "logo-black.svg",
            "logo-black.png",
            "logo-white.svg",
            "logo-white.png",
            "logo-white-on-black.png"
        ]
    );
    for f in &files {
        assert!(dir.join(f).metadata().unwrap().len() > 0, "{f}");
    }
    let black_svg = std::fs::read_to_string(dir.join("logo-black.svg")).unwrap();
    assert!(black_svg.contains("#000000") && !black_svg.contains("#ff0000"));
    let color_svg = std::fs::read_to_string(dir.join("logo-color.svg")).unwrap();
    assert!(color_svg.contains("#ff0000") && color_svg.contains("#0000ff"));
    let _ = std::fs::remove_dir_all(&dir);
}
