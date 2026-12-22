//! AI やスクリプトから図を組み立てるための「操作スクリプト（レシピ）」。
//!
//! 座標はすべて **描画領域に対する 0〜1 の割合**（左上が `[0, 0]`、右下が `[1, 1]`）で指定する。
//! グリッドの種類や密度に依存しないため、同じレシピを別のグリッドにもそのまま適用できる。
//! 塗る操作は文書の対称モードに従う。

mod describe;
mod exec;
mod parser;
mod schema;

pub use describe::{default_text_size, describe_document, render_text, report_text, summary_text};
pub use exec::{GridContext, apply_recipe};
pub use schema::{
    ApplyReport, DEFAULT_COLOR, ExportSpec, GridSpec, GuideSpec, NPoint, Op, Paint, Recipe,
    TransformAction, normalize_color, to_canvas, to_normalized,
};
