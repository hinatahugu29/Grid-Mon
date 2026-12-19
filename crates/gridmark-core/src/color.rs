//! 色変換（HSL）、配色の調和提案、配色バリエーションの生成。

use crate::document::Fills;
use crate::geometry::{format_hex_color, parse_hex_color};
use crate::grids::Cell;

/// RGB（0〜255）を HSL（h: 0〜360, s/l: 0〜1）へ変換する。
pub fn rgb_to_hsl(rgb: [u8; 3]) -> [f64; 3] {
    let r = rgb[0] as f64 / 255.0;
    let g = rgb[1] as f64 / 255.0;
    let b = rgb[2] as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d.abs() < 1e-12 {
        return [0.0, 0.0, l];
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < 1e-12 {
        ((g - b) / d).rem_euclid(6.0)
    } else if (max - g).abs() < 1e-12 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h * 60.0, s, l]
}

/// HSL を RGB へ変換する。
pub fn hsl_to_rgb(hsl: [f64; 3]) -> [u8; 3] {
    let h = hsl[0].rem_euclid(360.0) / 60.0;
    let s = hsl[1].clamp(0.0, 1.0);
    let l = hsl[2].clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    let to = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    [to(r), to(g), to(b)]
}

/// 色相を回転する。
pub fn hue_shift(rgb: [u8; 3], degrees: f64) -> [u8; 3] {
    let [h, s, l] = rgb_to_hsl(rgb);
    hsl_to_rgb([h + degrees, s, l])
}

/// 明度を加減する（delta: -1〜1）。
pub fn adjust_lightness(rgb: [u8; 3], delta: f64) -> [u8; 3] {
    let [h, s, l] = rgb_to_hsl(rgb);
    hsl_to_rgb([h, s, (l + delta).clamp(0.0, 1.0)])
}

/// 指定色に調和する色の候補（ラベル, RGB）を返す。
pub fn harmony_suggestions(rgb: [u8; 3]) -> Vec<(&'static str, [u8; 3])> {
    vec![
        ("補色", hue_shift(rgb, 180.0)),
        ("類似色 -30°", hue_shift(rgb, -30.0)),
        ("類似色 +30°", hue_shift(rgb, 30.0)),
        ("トライアド 120°", hue_shift(rgb, 120.0)),
        ("トライアド 240°", hue_shift(rgb, 240.0)),
        ("明るく", adjust_lightness(rgb, 0.18)),
        ("暗く", adjust_lightness(rgb, -0.18)),
    ]
}

/// 配色バリエーションの種類。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColorVariation {
    /// 色の反転（ネガ）。
    Invert,
    /// グレースケール（知覚輝度）。
    Grayscale,
    /// 色相を回転。
    HueShift(f64),
    /// 明度を加減。
    Lightness(f64),
}

impl ColorVariation {
    pub fn apply(self, rgb: [u8; 3]) -> [u8; 3] {
        match self {
            ColorVariation::Invert => [255 - rgb[0], 255 - rgb[1], 255 - rgb[2]],
            ColorVariation::Grayscale => {
                let y = (0.2126 * rgb[0] as f64 + 0.7152 * rgb[1] as f64 + 0.0722 * rgb[2] as f64)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                [y, y, y]
            }
            ColorVariation::HueShift(d) => hue_shift(rgb, d),
            ColorVariation::Lightness(d) => adjust_lightness(rgb, d),
        }
    }
}

/// 指定セル群（通常は現在のグリッド）の塗り色にバリエーションを適用した塗り状態を返す。
pub fn apply_variation(fills: &Fills, cells: &[Cell], variation: ColorVariation) -> Fills {
    let mut out = fills.clone();
    for cell in cells {
        if let Some(hex) = out.get_mut(&cell.id)
            && let Some([r, g, b, _]) = parse_hex_color(hex)
        {
            *hex = format_hex_color(variation.apply([r, g, b]));
        }
    }
    out
}
