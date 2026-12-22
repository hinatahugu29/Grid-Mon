//! 文書のテキスト可視化・要約・適用結果レポート生成。

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::DRAW_SIZE;
use crate::document::Document;
use crate::export_common::SmoothMode;
use crate::geometry::polygon_centroid;
use crate::grids::{Cell, GridType};

use super::exec::GridContext;
use super::schema::{ApplyReport, to_canvas, to_normalized};

/// 表示中の絵を文字の図にする（`.` は未塗り、色ごとに a, b, c… を割り当てる）。
///
/// 各文字は描画領域を `cols` × `rows` に分けた区画の中心点のセルの色を表す。
/// 四角グリッドで `cols = rows = 密度` にすると 1 文字 = 1 マスになる。
pub fn render_text(
    doc: &Document,
    ctx: &GridContext,
    cols: usize,
    rows: usize,
) -> (Vec<String>, BTreeMap<char, String>) {
    let fills = doc.visible_fills();
    let mut legend: BTreeMap<char, String> = BTreeMap::new();
    let mut by_color: HashMap<String, char> = HashMap::new();
    let symbols: Vec<char> = ('a'..='z').chain('A'..='Z').chain('0'..='9').collect();
    let mut out = Vec::with_capacity(rows);
    for r in 0..rows {
        let mut line = String::with_capacity(cols);
        for c in 0..cols {
            let p = to_canvas([
                (c as f64 + 0.5) / cols as f64,
                (r as f64 + 0.5) / rows as f64,
            ]);
            let ch = ctx
                .spatial
                .hit_test(p, &ctx.cells)
                .and_then(|i| fills.get(&ctx.cells[i].id))
                .map(|hex| {
                    let hex = hex.to_ascii_lowercase();
                    if let Some(ch) = by_color.get(&hex) {
                        return *ch;
                    }
                    let ch = symbols.get(by_color.len()).copied().unwrap_or('#');
                    by_color.insert(hex.clone(), ch);
                    legend.insert(ch, hex);
                    ch
                })
                .unwrap_or('.');
            line.push(ch);
        }
        out.push(line);
    }
    (out, legend)
}

/// 文書の状態を AI が読みやすい文章で要約する。
pub fn describe_document(doc: &Document, ctx: &GridContext) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    let fills = doc.visible_fills();
    let filled: Vec<&Cell> = ctx
        .cells
        .iter()
        .filter(|c| fills.contains_key(&c.id))
        .collect();
    let _ = writeln!(
        s,
        "グリッド: {} / 密度 {} / セル数 {}",
        serde_plain(&doc.grid.grid_type),
        doc.grid.density,
        ctx.cells.len()
    );
    let _ = writeln!(
        s,
        "対称: {} / 背景: {}",
        serde_plain(&doc.symmetry),
        serde_plain(&doc.background)
    );
    let _ = writeln!(
        s,
        "塗られたセル（表示中のレイヤーの合成）: {}",
        filled.len()
    );

    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for c in &filled {
        if let Some(hex) = fills.get(&c.id) {
            *counts.entry(hex.to_ascii_lowercase()).or_default() += 1;
        }
    }
    if !counts.is_empty() {
        let mut list: Vec<_> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let parts: Vec<String> = list.iter().map(|(c, n)| format!("{c}×{n}")).collect();
        let _ = writeln!(s, "使用色: {}", parts.join(", "));

        let (mut min, mut max) = ([f64::MAX; 2], [f64::MIN; 2]);
        for c in &filled {
            let p = to_normalized(polygon_centroid(&c.points));
            for k in 0..2 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        let _ = writeln!(
            s,
            "塗りの範囲（セル重心, 0〜1）: x {:.2}〜{:.2}, y {:.2}〜{:.2}",
            min[0], max[0], min[1], max[1]
        );
    }

    let count = doc.layer_count();
    if count > 1 {
        let _ = writeln!(s, "レイヤー（0 が一番下）:");
        for i in 0..count {
            let layer = &doc.layers[i];
            let n = ctx
                .cells
                .iter()
                .filter(|c| doc.layer_fills(i).contains_key(&c.id))
                .count();
            let _ = writeln!(
                s,
                "  [{i}] {}{}{} — {n} セル",
                layer.name,
                if layer.visible { "" } else { "（非表示）" },
                if i == doc.active_layer {
                    "（編集中）"
                } else {
                    ""
                },
            );
        }
    }
    if !doc.guides.is_empty() || doc.guides_only {
        let mode_note = if doc.guides_only {
            "（ガイドのみモード）"
        } else {
            ""
        };
        let _ = writeln!(s, "作図ガイド: {} 件{mode_note}", doc.guides.len());
    }
    if !doc.export.is_default() {
        let mut items: Vec<String> = Vec::new();
        if !doc.export.merge_same_color {
            items.push("結合=オフ".into());
        }
        if doc.export.smooth_mode != SmoothMode::Off {
            let mode = serde_plain(&doc.export.smooth_mode);
            let scope = serde_plain(&doc.export.smooth_scope);
            let pct = (doc.export.smooth_strength * 100.0).round() as i32;
            items.push(format!("外殻={mode}({scope}, {pct}%)"));
        }
        if doc.export.corner > 0.0 {
            let pct = (doc.export.corner * 100.0).round() as i32;
            let style = serde_plain(&doc.export.corner_style);
            let target = serde_plain(&doc.export.corner_target);
            items.push(format!("角丸={pct}%({style}/{target})"));
        }
        if doc.export.gap > 0.0 {
            let pct = (doc.export.gap * 100.0).round() as i32;
            items.push(format!("隙間={pct}%"));
        }
        if doc.export.trim {
            let pct = (doc.export.padding * 100.0).round() as i32;
            items.push(format!("トリム(余白{pct}%)"));
        }
        if doc.export.layer_groups {
            items.push("レイヤー別SVG".into());
        }
        if !items.is_empty() {
            let _ = writeln!(s, "書き出し設定: {}", items.join(", "));
        }
    }
    let _ = writeln!(
        s,
        "代表的なセルの一辺（0〜1）: {:.3}",
        ctx.cell_size / DRAW_SIZE
    );
    s
}

fn serde_plain<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// 文字の図の既定の大きさ。四角系は 1 文字 = 1 マス（最大 48）、その他は密度の 2 倍（最大 48）。
pub fn default_text_size(doc: &Document) -> usize {
    let d = doc.grid.clamped_density() as usize;
    match doc.grid.grid_type {
        GridType::Square | GridType::CircleInSquare | GridType::Octagon => d.min(48),
        GridType::Brick => (d * 2).min(48),
        gt if gt.is_construction() => 48,
        _ => (d * 2).min(48),
    }
}

/// 文書の要約と、文字の図（`text_size` が 0 なら既定の大きさ）を返す。
pub fn summary_text(doc: &Document, text_size: usize) -> String {
    use std::fmt::Write;
    let ctx = GridContext::for_document(doc);
    let mut s = describe_document(doc, &ctx);
    let n = if text_size == 0 {
        default_text_size(doc)
    } else {
        text_size.clamp(4, 96)
    };
    let (rows, legend) = render_text(doc, &ctx, n, n);
    let _ = writeln!(s, "\n文字の図（{n}×{n}、`.` は未塗り）:");
    for r in rows {
        let _ = writeln!(s, "  {r}");
    }
    if !legend.is_empty() {
        let parts: Vec<String> = legend.iter().map(|(c, hex)| format!("{c}={hex}")).collect();
        let _ = writeln!(s, "凡例: {}", parts.join(", "));
    }
    let d = doc.grid.clamped_density() as usize;
    if doc.grid.grid_type == GridType::Square && n < d {
        let _ = writeln!(
            s,
            "注: 密度 {d} を {n}×{n} に縮めた図です（1 文字 = 1 マスではありません）。\
             text 操作へそのまま写すと細部が失われます。"
        );
    }
    s
}

/// 適用結果の報告を文章にする。
pub fn report_text(report: &ApplyReport) -> String {
    use std::fmt::Write;
    let mut s = format!(
        "{} 件の操作を実行し、延べ {} セルが変わりました。\n",
        report.ops_applied, report.cells_changed
    );
    if !report.warnings.is_empty() {
        s.push_str("警告:\n");
        for w in &report.warnings {
            let _ = writeln!(s, "  - {w}");
        }
    }
    s
}
