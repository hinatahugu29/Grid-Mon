//! 下絵画像（RGBA バッファ）からの自動グリッド化（ワンクリック・トレース、Oklab 知覚色空間対応）。

use crate::CANVAS_SIZE;
use crate::document::Fills;
use crate::geometry::{Point, format_hex_color, polygon_centroid};
use crate::grids::Cell;

/// 自動グリッド化のオプション。
#[derive(Debug, Clone)]
pub struct TraceOptions {
    /// 減色後の最大色数（0 の場合は減色せずサンプリング色をそのまま使用）。
    pub max_colors: usize,
    /// このアルファ値未満のピクセルは透明とみなして塗らない（0〜255）。
    pub alpha_threshold: u8,
    /// 白背景に近いピクセル（R,G,B すべて 242 以上）を背景とみなして塗らない。
    pub ignore_white_bg: bool,
    /// 指定された場合、このパレット内の最も近い色へスナップする（`max_colors` より優先）。
    pub palette: Option<Vec<[u8; 3]>>,
    /// 下絵の拡大率（1.0 = キャンバス中央フィット、0.25〜3.0）。
    pub scale: f64,
    /// 下絵の X オフセット（キャンバス幅に対する割合、-0.5〜0.5）。
    pub offset_x: f64,
    /// 下絵の Y オフセット（キャンバス高さに対する割合、-0.5〜0.5）。
    pub offset_y: f64,
}

impl Default for TraceOptions {
    fn default() -> Self {
        Self {
            max_colors: 6,
            alpha_threshold: 128,
            ignore_white_bg: true,
            palette: None,
            scale: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }
}

/// 下絵画像がキャンバス論理座標（0..CANVAS_SIZE）上で占める矩形 `(min_x, min_y, img_w, img_h)` を返す。
pub fn underlay_canvas_rect(
    width: u32,
    height: u32,
    scale: f64,
    offset_x: f64,
    offset_y: f64,
) -> (f64, f64, f64, f64) {
    let aspect = width as f64 / height.max(1) as f64;
    let scale = if scale.is_finite() {
        scale.clamp(0.1, 4.0)
    } else {
        1.0
    };
    let offset_x = if offset_x.is_finite() { offset_x } else { 0.0 };
    let offset_y = if offset_y.is_finite() { offset_y } else { 0.0 };
    let (base_w, base_h) = if aspect >= 1.0 {
        (CANVAS_SIZE, CANVAS_SIZE / aspect)
    } else {
        (CANVAS_SIZE * aspect, CANVAS_SIZE)
    };
    let img_w = base_w * scale;
    let img_h = base_h * scale;
    let min_x = (CANVAS_SIZE - img_w) * 0.5 + offset_x * CANVAS_SIZE;
    let min_y = (CANVAS_SIZE - img_h) * 0.5 + offset_y * CANVAS_SIZE;
    (min_x, min_y, img_w, img_h)
}

/// RGBA バッファをキャンバス配置（中央フィット＋拡大率・オフセット）でサンプリングし、
/// 現在のグリッドセルを塗った `Fills` を返す。
///
/// 既存の `base_fills` のうち、今回対象外（別グリッド）の塗りは保持し、`cells` の塗りを置き換える。
pub fn trace_rgba_to_fills(
    rgba: &[u8],
    width: u32,
    height: u32,
    cells: &[Cell],
    base_fills: &Fills,
    options: &TraceOptions,
) -> Fills {
    let mut out = base_fills.clone();
    for c in cells {
        out.remove(&c.id);
    }
    let expected_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4));
    if width == 0 || height == 0 || expected_bytes.is_none_or(|n| rgba.len() < n) {
        return out;
    }

    let (min_x, min_y, img_w, img_h) = underlay_canvas_rect(
        width,
        height,
        options.scale,
        options.offset_x,
        options.offset_y,
    );

    let sample_rgba = |pt: Point| -> Option<[u8; 4]> {
        let u = (pt[0] - min_x) / img_w;
        let v = (pt[1] - min_y) / img_h;
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return None;
        }
        let px = ((u * width as f64).floor() as i64).clamp(0, width as i64 - 1) as usize;
        let py = ((v * height as f64).floor() as i64).clamp(0, height as i64 - 1) as usize;
        let idx = (py * width as usize + px) * 4;
        Some([rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]])
    };

    // 各セルの重心＋内側サンプル点から知覚的に最も代表的な色を選ぶ
    let mut sampled: Vec<(usize, [u8; 3])> = Vec::new();
    for (ci, cell) in cells.iter().enumerate() {
        if cell.points.len() < 3 {
            continue;
        }
        let center = polygon_centroid(&cell.points);
        let mut total = 0usize;
        let mut fg: Vec<([u8; 3], [f32; 3])> = Vec::with_capacity(7);
        let mut check_pt = |pt: Point| {
            if let Some([r, g, b, a]) = sample_rgba(pt) {
                total += 1;
                let white = options.ignore_white_bg && r >= 242 && g >= 242 && b >= 242;
                if a >= options.alpha_threshold && !white {
                    let rgb = [r, g, b];
                    fg.push((rgb, srgb_to_oklab(rgb)));
                }
            }
        };

        check_pt(center);
        let step = (cell.points.len() / 6).max(1);
        for p in cell.points.iter().step_by(step) {
            check_pt([
                center[0] + (p[0] - center[0]) * 0.5,
                center[1] + (p[1] - center[1]) * 0.5,
            ]);
        }

        // 半分以上が背景のマスは塗らない（形の縁のマスに、背景と混ざった淡い色が付くのを防ぐ）
        if fg.is_empty() || fg.len() * 2 < total {
            continue;
        }
        // 平均ではなく、Oklab 色空間で他の点との距離和が最も小さい点の色（メドイド代表色）を使う
        let rgb = fg
            .iter()
            .min_by(|(_, la), (_, lb)| {
                let da: f32 = fg.iter().map(|(_, o)| oklab_dist_sq(*la, *o)).sum();
                let db: f32 = fg.iter().map(|(_, o)| oklab_dist_sq(*lb, *o)).sum();
                da.total_cmp(&db)
            })
            .expect("fg is not empty")
            .0;
        sampled.push((ci, rgb));
    }

    if sampled.is_empty() {
        return out;
    }

    // パレットスナップまたは Oklab K-means 減色
    if let Some(pal) = options.palette.as_ref().filter(|p| !p.is_empty()) {
        let pal_lab: Vec<([u8; 3], [f32; 3])> =
            pal.iter().map(|&rgb| (rgb, srgb_to_oklab(rgb))).collect();
        for (ci, rgb) in sampled {
            let lab = srgb_to_oklab(rgb);
            let best = nearest_color_oklab(lab, &pal_lab);
            out.insert(cells[ci].id.clone(), format_hex_color(best));
        }
    } else if options.max_colors > 0 {
        let colors: Vec<[u8; 3]> = sampled.iter().map(|(_, rgb)| *rgb).collect();
        let centers = quantize_kmeans_oklab(&colors, options.max_colors);
        let centers_lab: Vec<([u8; 3], [f32; 3])> = centers
            .iter()
            .map(|&rgb| (rgb, srgb_to_oklab(rgb)))
            .collect();
        for (ci, rgb) in sampled {
            let lab = srgb_to_oklab(rgb);
            let best = nearest_color_oklab(lab, &centers_lab);
            out.insert(cells[ci].id.clone(), format_hex_color(best));
        }
    } else {
        for (ci, rgb) in sampled {
            out.insert(cells[ci].id.clone(), format_hex_color(rgb));
        }
    }

    out
}

fn srgb_to_linear(u: u8) -> f32 {
    let x = u as f32 / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(x: f32) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let s = if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round().clamp(0.0, 255.0) as u8
}

/// sRGB (0..=255) を知覚均等色空間 Oklab (L, a, b) へ変換する（Björn Ottosson の標準式）。
pub fn srgb_to_oklab(rgb: [u8; 3]) -> [f32; 3] {
    let r = srgb_to_linear(rgb[0]);
    let g = srgb_to_linear(rgb[1]);
    let b = srgb_to_linear(rgb[2]);

    let l = 0.41222146 * r + 0.53633255 * g + 0.051445995 * b;
    let m = 0.2119035 * r + 0.6806995 * g + 0.10739696 * b;
    let s = 0.08830246 * r + 0.28171885 * g + 0.6299787 * b;

    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();

    [
        0.21045426 * l_ + 0.7936178 * m_ - 0.004072047 * s_,
        1.9779985 * l_ - 2.4285922 * m_ + 0.4505937 * s_,
        0.025904037 * l_ + 0.78277177 * m_ - 0.80867577 * s_,
    ]
}

/// Oklab (L, a, b) を sRGB (0..=255) へ逆変換する。
pub fn oklab_to_srgb(lab: [f32; 3]) -> [u8; 3] {
    let [l, a, b] = lab;
    let l_ = l + 0.39633778 * a + 0.21580376 * b;
    let m_ = l - 0.105561346 * a - 0.06385417 * b;
    let s_ = l - 0.08948418 * a - 1.2914855 * b;

    let l3 = l_ * l_ * l_;
    let m3 = m_ * m_ * m_;
    let s3 = s_ * s_ * s_;

    let r = 4.0767417 * l3 - 3.3077116 * m3 + 0.23096994 * s3;
    let g = -1.268438 * l3 + 2.6097574 * m3 - 0.34131938 * s3;
    let b_out = -0.0041960863 * l3 - 0.7034186 * m3 + 1.7076147 * s3;

    [linear_to_srgb(r), linear_to_srgb(g), linear_to_srgb(b_out)]
}

fn oklab_dist_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dl = a[0] - b[0];
    let da = a[1] - b[1];
    let db = a[2] - b[2];
    dl * dl + da * da + db * db
}

fn nearest_color_oklab(lab: [f32; 3], palette: &[([u8; 3], [f32; 3])]) -> [u8; 3] {
    let Some(&(mut best, first_lab)) = palette.first() else {
        return [0, 0, 0];
    };
    let mut best_d = oklab_dist_sq(lab, first_lab);
    for &(rgb, p_lab) in &palette[1..] {
        let d = oklab_dist_sq(lab, p_lab);
        if d < best_d {
            best_d = d;
            best = rgb;
        }
    }
    best
}

/// Oklab 知覚色空間での決定論的な最遠点初期化 + K-means 減色。
fn quantize_kmeans_oklab(colors: &[[u8; 3]], k: usize) -> Vec<[u8; 3]> {
    if colors.is_empty() {
        return Vec::new();
    }
    let labs: Vec<[f32; 3]> = colors.iter().map(|&c| srgb_to_oklab(c)).collect();
    let k = k.clamp(1, labs.len());

    let mut centers: Vec<[f32; 3]> = Vec::with_capacity(k);
    centers.push(labs[0]);
    while centers.len() < k {
        let mut farthest = labs[0];
        let mut max_min_d = 0.0f32;
        for &c in &labs {
            let min_d = centers
                .iter()
                .map(|&ct| oklab_dist_sq(c, ct))
                .fold(f32::INFINITY, f32::min);
            if min_d > max_min_d {
                max_min_d = min_d;
                farthest = c;
            }
        }
        if max_min_d <= 1e-10 {
            break;
        }
        centers.push(farthest);
    }

    let k = centers.len();
    for _ in 0..14 {
        let mut sums = vec![[0.0f64; 3]; k];
        let mut counts = vec![0u64; k];
        for &c in &labs {
            let mut best_i = 0;
            let mut best_d = oklab_dist_sq(c, centers[0]);
            for (i, &ct) in centers.iter().enumerate().skip(1) {
                let d = oklab_dist_sq(c, ct);
                if d < best_d {
                    best_d = d;
                    best_i = i;
                }
            }
            sums[best_i][0] += c[0] as f64;
            sums[best_i][1] += c[1] as f64;
            sums[best_i][2] += c[2] as f64;
            counts[best_i] += 1;
        }
        let mut max_shift = 0.0f32;
        for i in 0..k {
            if counts[i] > 0 {
                let inv = 1.0 / counts[i] as f64;
                let next = [
                    (sums[i][0] * inv) as f32,
                    (sums[i][1] * inv) as f32,
                    (sums[i][2] * inv) as f32,
                ];
                max_shift = max_shift.max(oklab_dist_sq(next, centers[i]));
                centers[i] = next;
            }
        }
        if max_shift < 1e-8 {
            break;
        }
    }
    centers.into_iter().map(oklab_to_srgb).collect()
}
