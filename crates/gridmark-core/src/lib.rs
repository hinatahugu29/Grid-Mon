//! Grid-Mon コアライブラリ（GUI非依存）。

pub mod arrangement;
pub mod brush;
pub mod color;
pub mod document;
pub mod export_common;
pub mod export_kit;
pub mod export_png;
pub mod export_svg;
pub mod generate;
pub mod geometry;
pub mod grids;
pub mod script;
pub mod selection;
pub mod shapes;
pub mod trace;

/// 論理キャンバスサイズ（SVG 準拠 1000 x 1000）。
pub const CANVAS_SIZE: f64 = 1000.0;
/// 外周マージン。
pub const CANVAS_MARGIN: f64 = 40.0;
/// 描画領域の開始座標。
pub const DRAW_MIN: f64 = CANVAS_MARGIN;
/// 描画領域の終了座標。
pub const DRAW_MAX: f64 = CANVAS_SIZE - CANVAS_MARGIN;
/// 描画領域の幅・高さ（920 x 920）。
pub const DRAW_SIZE: f64 = CANVAS_SIZE - CANVAS_MARGIN * 2.0;
/// キャンバス中心座標。
pub const CANVAS_CENTER: f64 = CANVAS_SIZE * 0.5;
