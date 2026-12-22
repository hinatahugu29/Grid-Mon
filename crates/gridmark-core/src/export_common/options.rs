//! 書き出しオプション型と数値サニタイズ。

use serde::{Deserialize, Serialize};

/// セル間の隙間の上限（セルを重心へ向けて縮める割合）。
pub const MAX_GAP: f64 = 0.4;
/// パディングの上限（内容の一辺に対する割合）。
pub const MAX_PADDING: f64 = 0.5;
/// 角丸・フィレットの上限（代表的なセルの一辺に対する倍率、最大 4 セル分）。
pub const MAX_CORNER: f64 = 4.0;

pub(crate) fn clamp_finite(v: f64, min: f64, max: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        v.clamp(min, max)
    } else {
        fallback
    }
}

fn default_true() -> bool {
    true
}

fn default_padding() -> f64 {
    0.1
}

fn default_smooth_strength() -> f64 {
    0.5
}

/// ドット絵・グリッド塗りの外殻スムージング方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmoothMode {
    /// スムージングなし（従来のグリッド輪郭のまま）。
    #[default]
    Off,
    /// 斜めつなぎ（階段状の凹凸を斜め線で滑らかに繋ぐ。長い直線・直角はシャープに維持）。
    Diagonal,
    /// 曲線スムージング（Chaikin コーナーカッティングによる滑らかな曲線化）。
    Curve,
}

impl SmoothMode {
    pub const ALL: [SmoothMode; 3] = [SmoothMode::Off, SmoothMode::Diagonal, SmoothMode::Curve];
}

/// 外殻スムージングの適用範囲（多色ドット絵での色境目の扱い）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmoothScope {
    /// 外殻のみ（背景と接する外周だけを滑らかにし、色同士の境界頂点は固定して隙間を防ぐ）。
    #[default]
    Outer,
    /// 全体（色同士の境界も同期して滑らかにする。3色以上の T 字交差点は固定）。
    All,
}

impl SmoothScope {
    pub const ALL: [SmoothScope; 2] = [SmoothScope::Outer, SmoothScope::All];
}

/// 角の加工形状（フィレット＝真円弧 / チャンファー＝斜め面取り）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CornerStyle {
    #[default]
    Round,
    Chamfer,
}

impl CornerStyle {
    pub const ALL: [CornerStyle; 2] = [CornerStyle::Round, CornerStyle::Chamfer];
}

/// 角丸・フィレットを適用する対象の角。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CornerTarget {
    /// 外角・内角の両方。
    #[default]
    Both,
    /// 外角（凸・出っ張り）のみ。
    Outer,
    /// 内角（凹・くぼみ・穴の角）のみ。
    Inner,
}

impl CornerTarget {
    pub const ALL: [CornerTarget; 3] = [
        CornerTarget::Both,
        CornerTarget::Outer,
        CornerTarget::Inner,
    ];
}

/// 特定の頂点（角）に対する個別フィレット指定（キャンバス論理座標）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CornerOverride {
    pub x: f64,
    pub y: f64,
    /// 代表的なセルの一辺に対するフィレット半径倍率（0.0 は直角固定、最大 `MAX_CORNER`）。
    pub radius: f64,
    /// 個別の形状指定（省略時は文書全体の `corner_style` に従う）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<CornerStyle>,
}

/// 書き出しオプション（文書 JSON にも保存される）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ExportOptions {
    /// true の場合、同色の隣接セルをブーリアンユニオンで 1 形状へ結合する（SVG / PNG 共通）。
    #[serde(default = "default_true")]
    pub merge_same_color: bool,
    /// true の場合、塗られた範囲に合わせて正方形に切り抜く。
    #[serde(default)]
    pub trim: bool,
    /// トリム時に四辺へ足す余白（内容の一辺に対する割合、0.0〜0.5）。
    #[serde(default = "default_padding")]
    pub padding: f64,
    /// セル間の隙間（各セルを重心へ縮める割合、0.0〜0.4）。
    #[serde(default)]
    pub gap: f64,
    /// 角丸・フィレットの半径（代表的なセルの一辺に対する倍率、0.0〜4.0）。
    #[serde(default)]
    pub corner: f64,
    /// 角の加工形状（丸 / 面取り）。
    #[serde(default)]
    pub corner_style: CornerStyle,
    /// 角加工の対象（両方 / 外角のみ / 内角のみ）。
    #[serde(default)]
    pub corner_target: CornerTarget,
    /// SVG 書き出し時に表示中レイヤーごとに `<g>` でグループ分けするか。
    #[serde(default)]
    pub layer_groups: bool,
    /// 外殻スムージング方式（オフ / 斜めつなぎ / 曲線）。
    #[serde(default)]
    pub smooth_mode: SmoothMode,
    /// 外殻スムージングの適用範囲（外殻のみ / 全体）。
    #[serde(default)]
    pub smooth_scope: SmoothScope,
    /// 外殻スムージングの強さ（0.0〜1.0、既定 0.5）。
    #[serde(default = "default_smooth_strength")]
    pub smooth_strength: f64,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            merge_same_color: true,
            trim: false,
            padding: default_padding(),
            gap: 0.0,
            corner: 0.0,
            corner_style: CornerStyle::Round,
            corner_target: CornerTarget::Both,
            layer_groups: false,
            smooth_mode: SmoothMode::Off,
            smooth_scope: SmoothScope::Outer,
            smooth_strength: default_smooth_strength(),
        }
    }
}

impl ExportOptions {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// 非有限値（NaN / Inf）や範囲外値を安全な範囲へ補正する。
    pub fn sanitize(&mut self) {
        self.padding = clamp_finite(self.padding, 0.0, MAX_PADDING, default_padding());
        self.gap = clamp_finite(self.gap, 0.0, MAX_GAP, 0.0);
        self.corner = clamp_finite(self.corner, 0.0, MAX_CORNER, 0.0);
        self.smooth_strength = clamp_finite(
            self.smooth_strength,
            0.0,
            1.0,
            default_smooth_strength(),
        );
    }

    /// 外殻スムージングが実効的に有効かどうか。
    pub fn smoothing_active(&self) -> bool {
        self.smooth_mode != SmoothMode::Off
            && clamp_finite(self.smooth_strength, 0.0, 1.0, 0.0) > 1e-4
    }
}
