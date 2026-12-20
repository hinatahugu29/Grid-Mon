//! 下絵画像（RGBA バッファ）からの自動グリッド化（ワンクリック・トレース）。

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
}

impl Default for TraceOptions {
    fn default() -> Self {
        Self {
            max_colors: 6,
            alpha_threshold: 128,
            ignore_white_bg: true,
            palette: None,
        }
    }
}

/// RGBA バッファをキャンバス中央フィットでサンプリングし、現在のグリッドセルを塗った `Fills` を返す。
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
    if width == 0 || height == 0 || rgba.len() < (width as usize * height as usize * 4) {
        return out;
    }

    // 下絵描画（canvas.rs）と同じく、キャンバス全体（0..CANVAS_SIZE）に縦横比を保って中央フィット
    let aspect = width as f64 / height as f64;
    let (img_w, img_h) = if aspect >= 1.0 {
        (CANVAS_SIZE, CANVAS_SIZE / aspect)
    } else {
        (CANVAS_SIZE * aspect, CANVAS_SIZE)
    };
    let min_x = (CANVAS_SIZE - img_w) * 0.5;
    let min_y = (CANVAS_SIZE - img_h) * 0.5;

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

    // 各セルの重心＋内側サンプル点から平均色を計算
    let mut sampled: Vec<(usize, [u8; 3])> = Vec::new();
    for (ci, cell) in cells.iter().enumerate() {
        if cell.points.len() < 3 {
            continue;
        }
        let center = polygon_centroid(&cell.points);
        let mut r_sum = 0u64;
        let mut g_sum = 0u64;
        let mut b_sum = 0u64;
        let mut a_sum = 0u64;
        let mut count = 0u64;
        let mut opaque_count = 0u64;

        let mut check_pt = |pt: Point| {
            if let Some([r, g, b, a]) = sample_rgba(pt) {
                count += 1;
                a_sum += a as u64;
                if a >= options.alpha_threshold {
                    opaque_count += 1;
                    r_sum += r as u64;
                    g_sum += g as u64;
                    b_sum += b as u64;
                }
            }
        };

        check_pt(center);
        // 頂点数が多い場合でも最大 6 点まで均等サンプル
        let step = (cell.points.len() / 6).max(1);
        for p in cell.points.iter().step_by(step) {
            check_pt([
                center[0] + (p[0] - center[0]) * 0.5,
                center[1] + (p[1] - center[1]) * 0.5,
            ]);
        }

        if count == 0 || opaque_count == 0 {
            continue;
        }
        let avg_a = (a_sum / count) as u8;
        if avg_a < options.alpha_threshold {
            continue;
        }
        let rgb = [
            (r_sum / opaque_count) as u8,
            (g_sum / opaque_count) as u8,
            (b_sum / opaque_count) as u8,
        ];
        if options.ignore_white_bg && rgb[0] >= 242 && rgb[1] >= 242 && rgb[2] >= 242 {
            continue;
        }
        sampled.push((ci, rgb));
    }

    if sampled.is_empty() {
        return out;
    }

    // パレットスナップまたは K-means 減色
    if let Some(pal) = options.palette.as_ref().filter(|p| !p.is_empty()) {
        for (ci, rgb) in sampled {
            let best = nearest_color(rgb, pal);
            out.insert(cells[ci].id.clone(), format_hex_color(best));
        }
    } else if options.max_colors > 0 {
        let colors: Vec<[u8; 3]> = sampled.iter().map(|(_, rgb)| *rgb).collect();
        let centers = quantize_kmeans(&colors, options.max_colors);
        for (ci, rgb) in sampled {
            let best = nearest_color(rgb, &centers);
            out.insert(cells[ci].id.clone(), format_hex_color(best));
        }
    } else {
        for (ci, rgb) in sampled {
            out.insert(cells[ci].id.clone(), format_hex_color(rgb));
        }
    }

    out
}

fn color_dist_sq(a: [u8; 3], b: [u8; 3]) -> u32 {
    let dr = a[0] as i32 - b[0] as i32;
    let dg = a[1] as i32 - b[1] as i32;
    let db = a[2] as i32 - b[2] as i32;
    (dr * dr + dg * dg + db * db) as u32
}

fn nearest_color(rgb: [u8; 3], palette: &[[u8; 3]]) -> [u8; 3] {
    let mut best = palette[0];
    let mut best_d = color_dist_sq(rgb, best);
    for &p in &palette[1..] {
        let d = color_dist_sq(rgb, p);
        if d < best_d {
            best_d = d;
            best = p;
        }
    }
    best
}

/// 決定論的な最遠点初期化 + K-means による簡易減色。
fn quantize_kmeans(colors: &[[u8; 3]], k: usize) -> Vec<[u8; 3]> {
    let k = k.clamp(1, colors.len());
    // 初期中心: 最初の色から順に、既存中心から最も遠い色を選ぶ（決定論的）
    let mut centers: Vec<[u8; 3]> = Vec::with_capacity(k);
    centers.push(colors[0]);
    while centers.len() < k {
        let mut farthest = colors[0];
        let mut max_min_d = 0u32;
        for &c in colors {
            let min_d = centers
                .iter()
                .map(|&ct| color_dist_sq(c, ct))
                .min()
                .unwrap_or(0);
            if min_d > max_min_d {
                max_min_d = min_d;
                farthest = c;
            }
        }
        if max_min_d == 0 {
            break;
        }
        centers.push(farthest);
    }

    let k = centers.len();
    for _ in 0..12 {
        let mut sums = vec![[0u64; 3]; k];
        let mut counts = vec![0u64; k];
        for &c in colors {
            let mut best_i = 0;
            let mut best_d = color_dist_sq(c, centers[0]);
            for (i, &ct) in centers.iter().enumerate().skip(1) {
                let d = color_dist_sq(c, ct);
                if d < best_d {
                    best_d = d;
                    best_i = i;
                }
            }
            sums[best_i][0] += c[0] as u64;
            sums[best_i][1] += c[1] as u64;
            sums[best_i][2] += c[2] as u64;
            counts[best_i] += 1;
        }
        let mut moved = false;
        for i in 0..k {
            if let (Some(r), Some(g), Some(b)) = (
                sums[i][0].checked_div(counts[i]),
                sums[i][1].checked_div(counts[i]),
                sums[i][2].checked_div(counts[i]),
            ) {
                let next = [r as u8, g as u8, b as u8];
                if next != centers[i] {
                    centers[i] = next;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }

    centers
}
