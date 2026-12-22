//! ロゴの使い分け用バリエーション一式（カラー・白地・単色の黒・単色の白・黒地に白）の書き出し。

use std::fs;
use std::path::Path;

use crate::document::{Background, Document, Fills};
use crate::export_common::ExportOptions;
use crate::export_png::export_png_to_file_with_options;
use crate::export_svg::export_svg_to_file_with_options;
use crate::geometry::parse_hex_color;
use crate::grids::Cell;
use crate::trace::srgb_to_oklab;

/// 単色版に使う色。
pub const KIT_BLACK: &str = "#000000";
pub const KIT_WHITE: &str = "#ffffff";

/// バリエーション 1 つ分の定義。
struct KitVariant {
    /// ファイル名（拡張子なし）。
    name: &'static str,
    /// 塗りをすべてこの色にする（`None` なら元の色のまま）。
    mono: Option<&'static str>,
    background: Background,
    /// SVG も書き出すか（背景つきは PNG だけ。SVG は透過で使う前提）。
    svg: bool,
}

const VARIANTS: [KitVariant; 5] = [
    KitVariant {
        name: "logo-color",
        mono: None,
        background: Background::Transparent,
        svg: true,
    },
    KitVariant {
        name: "logo-color-on-white",
        mono: None,
        background: Background::White,
        svg: false,
    },
    KitVariant {
        name: "logo-black",
        mono: Some(KIT_BLACK),
        background: Background::Transparent,
        svg: true,
    },
    KitVariant {
        name: "logo-white",
        mono: Some(KIT_WHITE),
        background: Background::Transparent,
        svg: true,
    },
    KitVariant {
        name: "logo-white-on-black",
        mono: Some(KIT_WHITE),
        background: Background::Black,
        svg: false,
    },
];

/// 明るさ（Oklab の L）の差がこれ未満の配色は、すべてを「インク」として扱う（単色の絵とみなす）。
const KNOCKOUT_MIN_SPREAD: f32 = 0.2;

/// 単色版を作る。表示中のレイヤーを重ねて 1 枚にし、塗りをすべて `color` にする。
///
/// 色が 1 種類（または明るさがほぼ同じ）なら形をそのまま 1 色にする。明るさの違う色があるときは、
/// 暗い側の色だけをインクにし、明るい側の色は抜く（穴にする）。こうすると、たとえば紺の盾に黄色の
/// 十字のようなロゴでも、十字が抜けた形として残り、単色でも絵柄が分かる。
pub fn monochrome(doc: &Document, color: &str) -> Document {
    let visible = doc.visible_fills().into_owned();
    let lightness =
        |hex: &str| parse_hex_color(hex).map(|[r, g, b, _]| srgb_to_oklab([r, g, b])[0]);
    let ls: Vec<f32> = visible.values().filter_map(|h| lightness(h)).collect();
    let (min, max) = ls
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), &l| (lo.min(l), hi.max(l)));
    let threshold = (max - min >= KNOCKOUT_MIN_SPREAD).then_some((min + max) * 0.5);

    let mut fills = Fills::new();
    for (id, hex) in visible {
        let knocked_out = match (threshold, lightness(&hex)) {
            (Some(t), Some(l)) => l > t,
            _ => false,
        };
        if !knocked_out {
            fills.insert(id, color.to_string());
        }
    }
    let mut out = doc.clone_with_fills(fills);
    out.layers.clear();
    out.active_layer = 0;
    out
}

/// 指定フォルダへバリエーション一式を書き出し、書き出したファイル名を返す。
///
/// - `logo-color`（.svg / .png）: 元の配色・透過
/// - `logo-color-on-white.png`: 元の配色・白地
/// - `logo-black`（.svg / .png）: 単色の黒・透過（明るい背景向け）
/// - `logo-white`（.svg / .png）: 単色の白・透過（暗い背景・写真の上向け）
/// - `logo-white-on-black.png`: 単色の白・黒地
pub fn export_logo_kit(
    doc: &Document,
    cells: &[Cell],
    options: &ExportOptions,
    png_size: u32,
    dir: &Path,
) -> Result<Vec<String>, String> {
    fs::create_dir_all(dir).map_err(|e| format!("フォルダの作成に失敗しました: {e}"))?;
    let mut written = Vec::new();
    for v in &VARIANTS {
        let mut variant = match v.mono {
            Some(color) => monochrome(doc, color),
            None => doc.clone(),
        };
        variant.background = v.background;
        if v.svg {
            let name = format!("{}.svg", v.name);
            export_svg_to_file_with_options(&variant, cells, *options, &dir.join(&name))?;
            written.push(name);
        }
        let name = format!("{}.png", v.name);
        export_png_to_file_with_options(&variant, cells, png_size, options, &dir.join(&name))?;
        written.push(name);
    }
    Ok(written)
}
