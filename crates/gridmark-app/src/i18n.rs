//! UI 表示文字列の集約（将来の多言語化に備えて一箇所で管理）。

use gridmark_core::document::{Background, Symmetry};
use gridmark_core::grids::GridType;

pub const APP_TITLE: &str = "Grid-Mon";

pub const MENU_FILE: &str = "ファイル";
pub const MENU_NEW: &str = "新規作成 (Ctrl+N)";
pub const MENU_LOAD_SAMPLE: &str = "サンプルを読み込む";
pub const MENU_GALLERY: &str = "テンプレートギャラリー...";
pub const MENU_APPLY_RECIPE: &str = "AI のレシピを適用...";
pub const MENU_OPEN: &str = "開く... (Ctrl+O)";
pub const MENU_WATCH_FILE: &str = "外部変更を自動再読み込み";
pub const MENU_SAVE: &str = "保存 (Ctrl+S)";
pub const MENU_SAVE_AS: &str = "名前を付けて保存... (Ctrl+Shift+S)";
pub const MENU_EXPORT_SVG: &str = "SVG 書き出し... (Ctrl+E)";
pub const MENU_COPY_SVG: &str = "SVG をクリップボードへコピー (Ctrl+Shift+C)";
pub const MENU_EXPORT_PNG: &str = "PNG 書き出し...";
pub const MENU_EXPORT_FAVICON: &str = "favicon セット書き出し...";
pub const MENU_EXPORT_KIT: &str = "バリエーション一式を書き出し（カラー・単色の黒/白）...";

pub const MENU_EDIT: &str = "編集";
pub const MENU_UNDO: &str = "元に戻す (Ctrl+Z)";
pub const MENU_REDO: &str = "やり直す (Ctrl+Shift+Z)";
pub const MENU_CLEAR_GRID: &str = "現在のグリッドを全消去";
pub const MENU_GENERATOR: &str = "ランダム案を生成...";
pub const MENU_SNAPSHOT_SAVE: &str = "現在の状態をスナップショット保存";
pub const MENU_SNAPSHOTS: &str = "案の比較（スナップショット）...";
pub const MENU_PREVIEW_WINDOW: &str = "仕上がり・アイコン枠・ロックアッププレビュー...";

pub const MENU_HELP: &str = "ヘルプ";
pub const MENU_SHORTCUTS: &str = "ショートカット一覧 (F1)";

pub const SEC_GRID_TYPE: &str = "グリッド種別";
pub const SEC_DENSITY: &str = "密度";
pub const SEC_COLOR: &str = "色";
pub const SEC_SYMMETRY: &str = "対称";
pub const SEC_BACKGROUND: &str = "背景";
pub const SEC_DISPLAY: &str = "表示";
pub const SEC_EDIT: &str = "編集";
pub const SEC_EXPORT: &str = "書き出し";
pub const SEC_PREVIEW: &str = "リアルタイムプレビュー";
pub const LABEL_PNG_SIZE: &str = "PNG サイズ";

pub const TOOL_BRUSH: &str = "塗る (B)";
pub const TOOL_ERASER: &str = "消しゴム (E)";
pub const TOOL_BUCKET: &str = "バケツ (F)";
pub const TOOL_LINE: &str = "直線 (L)";
pub const TOOL_RECT: &str = "矩形 (U)";
pub const TOOL_ELLIPSE: &str = "楕円 (O)";
pub const TOOL_SELECT: &str = "選択 (M)";
pub const TOOL_FILLET: &str = "角丸 (C)";
pub const TOOL_GUIDE: &str = "作図 (D)";
pub const HINT_GUIDE: &str =
    "左ドラッグで円・長方形・直線などを配置し、交差領域をそのまま塗れます（右クリックで最寄りガイドを削除）";
pub const HINT_FILLET: &str =
    "角を左ドラッグで半径調整・クリックで丸/直角切替・Alt+クリックで丸/面取り切替・右クリックで個別設定リセット（対称モード連動）";
pub const LABEL_SHOW_FILLET_PREVIEW: &str = "キャンバスに角丸・仕上がり表示 (K)";
pub const LABEL_SELECTION: &str = "選択範囲";
pub const BTN_FLIP_H: &str = "左右反転 (H)";
pub const BTN_FLIP_V: &str = "上下反転 (V)";
pub const BTN_ROTATE_CW: &str = "右90° (T)";
pub const BTN_ROTATE_CCW: &str = "左90° (Shift+T)";
pub const BTN_DELETE_SELECTION: &str = "削除 (Del)";
pub const BTN_SELECT_ALL: &str = "全選択 (Ctrl+A)";
pub const BTN_CLEAR_SELECTION: &str = "解除 (Esc)";
pub const HINT_SELECTION: &str =
    "選択内をドラッグで移動・Ctrl+ドラッグで複製・矢印キーで1セル移動・Ctrl+クリックで同じ色のつながりを選択";
pub const LABEL_BRUSH_SIZE: &str = "ペンの太さ";
pub const LABEL_ERASER_SIZE: &str = "消しゴムの太さ";
pub const HINT_TOOL_SIZE: &str = ", / . キーでも変更";
pub const HINT_ERASER_REGION: &str = "Ctrl+クリックで同じ色のつながりをまとめて消去";
pub const LABEL_HARMONY: &str = "調和する色（補色・類似色・トライアド・明暗）";
pub const LABEL_RECENT_COLORS: &str = "最近使った色";
pub const LABEL_CORNER: &str = "角丸";
pub const BTN_VARIATIONS: &str = "配色バリエーションを比較...";
pub const BTN_GENERATOR: &str = "ランダム案を生成...";
pub const BTN_SNAPSHOT_SAVE: &str = "案を保存";
pub const BTN_SNAPSHOTS: &str = "案を比較...";
pub const BTN_PREVIEW_WINDOW: &str = "アイコン枠・ロックアップを確認...";
pub const BTN_TRACE_UNDERLAY: &str = "グリッドへ自動トレース";
pub const SEC_UNDERLAY: &str = "下絵";
pub const BTN_LOAD_UNDERLAY: &str = "画像を読み込む...";
pub const BTN_CLEAR_UNDERLAY: &str = "外す";
pub const LABEL_UNDERLAY_OPACITY: &str = "不透明度";
pub const HINT_UNDERLAY: &str =
    "PNG / JPEG / WebP / BMP をなぞり描き用に敷きます（書き出し・保存には含まれません）";
pub const MENU_RECENT: &str = "最近使ったファイル";
pub const SEC_LAYERS: &str = "レイヤー（上が手前・最大3枚）";
pub const HINT_LAYER_VISIBLE: &str = "表示 / 非表示（非表示のレイヤーは書き出しにも含まれません）";
pub const WARN_LAYER_HIDDEN: &str = "編集中のレイヤーは非表示です";
pub const BTN_LAYER_ADD: &str = "追加";
pub const BTN_LAYER_REMOVE: &str = "削除";
pub const BTN_LAYER_UP: &str = "上へ";
pub const BTN_LAYER_DOWN: &str = "下へ";
pub const BTN_LAYER_MERGE: &str = "下に統合";
pub const MENU_RECENT_EMPTY: &str = "（なし）";
pub const LABEL_PALETTE_PRESET: &str = "パレット";
pub const LABEL_USED_COLORS: &str = "このレイヤーの使用色（クリックで選択・左の色で一括置換）";
pub const LABEL_CUSTOM_COLOR: &str = "自由色";
pub const LABEL_SHOW_GRID_LINES: &str = "グリッド線・対称ガイドを表示 (G)";
pub const LABEL_CARRY_OVER: &str = "種別切替時に今の絵を写す";
pub const BTN_RESET_VIEW: &str = "100%に戻す";
pub const BTN_UNDO: &str = "元に戻す";
pub const BTN_REDO: &str = "やり直す";
pub const BTN_CLEAR: &str = "全消去";
pub const BTN_EXPORT_SVG: &str = "SVG 書き出し";
pub const BTN_COPY_SVG: &str = "SVG コピー";
pub const LABEL_MERGE_SVG: &str = "同色セルを結合して出力（SVG / PNG）";
pub const BTN_EXPORT_PNG: &str = "PNG 書き出し";
pub const BTN_COPY_PNG: &str = "PNG コピー";
pub const BTN_COPY_JSON: &str = "JSON コピー";
pub const MENU_COPY_PNG: &str = "PNG をクリップボードへコピー";
pub const MENU_COPY_JSON: &str = "保存データ（JSON）をクリップボードへコピー";
pub const BTN_EXPORT_FAVICON: &str = "favicon セット書き出し...";
pub const BTN_EXPORT_KIT: &str = "バリエーション一式...";
pub const LABEL_TRIM: &str = "塗った範囲に合わせて余白を詰める";
pub const LABEL_PADDING: &str = "余白";
pub const LABEL_GAP: &str = "セル間の隙間";

pub const DIALOG_UNSAVED_TITLE: &str = "未保存の変更があります";
pub const DIALOG_UNSAVED_BODY: &str = "変更を保存せずに続行しますか？";
pub const DIALOG_EXTERNAL_TITLE: &str = "ファイルが外部で更新されました";
pub const DIALOG_EXTERNAL_BODY: &str =
    "開いているファイルが CLI・MCP などで更新されましたが、まだ保存していない編集があります。\n外部の内容を読み込んでも、「元に戻す」で今の編集に戻せます。";
pub const BTN_EXTERNAL_LOAD: &str = "外部の内容を読み込む";
pub const BTN_EXTERNAL_KEEP: &str = "今の編集を残す";
pub const BTN_SAVE_AND_CONTINUE: &str = "保存して続行";
pub const BTN_DISCARD_AND_CONTINUE: &str = "破棄して続行";
pub const BTN_CANCEL: &str = "キャンセル";

pub const DIALOG_SHORTCUTS_TITLE: &str = "ショートカット・操作一覧";
pub const BTN_CLOSE: &str = "閉じる";

pub const HINT_CONTROLS: &str =
    "ホイール: ズーム / 中ドラッグ・Space: 移動 / Shift+左: スポイト / F1: 一覧";

pub const SHORTCUT_ROWS: &[(&str, &str)] = &[
    ("左クリック / ドラッグ", "セルを塗る（消しゴム時は消す・図形ツール時は範囲指定）"),
    ("右ドラッグ / Alt + 左", "セルを消す"),
    ("Shift + 左 / I + 左", "スポイト（セルの色を拾う）"),
    ("マウスホイール", "カーソル位置を中心にズーム"),
    ("中ドラッグ / Space + 左", "キャンバスを移動（パン）"),
    ("中ダブルクリック / R / Ctrl+0", "ズーム・位置をリセット"),
    ("+ / -", "段階ズームイン / アウト"),
    ("B / E / F", "塗る / 消しゴム / バケツ塗り"),
    (", / .", "ペン・消しゴムの太さを -1 / +1（消しゴム使用中は消しゴムの太さ）"),
    ("消しゴム + Ctrl+左クリック", "同じ色のつながりをまとめて消す"),
    ("L / U / O", "直線 / 矩形 / 楕円（ドラッグで範囲、右ドラッグで消去）"),
    ("M", "範囲選択（選択内ドラッグで移動、Ctrl+ドラッグで複製、Ctrl+クリックで同じ色のつながりを選択、右クリックで解除）"),
    ("C", "角丸（フィレット）ツール（角を左ドラッグで半径調整、クリックで丸/直角切替、Alt+クリックで丸/面取り切替、右クリックでリセット）"),
    ("D", "作図ガイドツール（円・長方形・直線・正六角形をドラッグ配置して交差領域を塗る、右クリックで削除）"),
    ("K", "キャンバスに角丸・仕上がり表示を切替"),
    ("H / V / T / Shift+T", "選択範囲を左右反転 / 上下反転 / 右90° / 左90°"),
    ("Del / Esc / 矢印", "選択範囲を削除 / 選択解除 / 1セル移動"),
    ("Ctrl+A / Ctrl+C / Ctrl+X / Ctrl+V", "全選択 / コピー / 切り取り / 同じ位置に貼り付け"),
    ("1〜9, 0", "パレットの 1〜10 番の色を選択"),
    ("G", "グリッド線の表示／非表示"),
    ("S", "対称モードを順に切替"),
    ("[ / ]", "グリッド密度を -1 / +1"),
    ("Tab", "背景を順に切替（透明 / 白 / 黒）"),
    ("Ctrl+Z / Ctrl+Shift+Z", "元に戻す / やり直す"),
    ("Ctrl+N / Ctrl+O", "新規作成 / 開く"),
    ("Ctrl+S / Ctrl+Shift+S", "保存 / 名前を付けて保存"),
    ("Ctrl+E", "SVG 書き出し"),
    ("Ctrl+Shift+C", "SVG をクリップボードへコピー"),
    ("Ctrl+Shift+V", "クリップボードの画像を下絵として貼り付け"),
    ("F1 / ?", "このショートカット一覧を表示"),
];

pub fn grid_type_label(gt: GridType) -> &'static str {
    match gt {
        GridType::Square => "四角",
        GridType::Diag => "四角＋対角線",
        GridType::Tri => "三角形",
        GridType::Hex => "六角形",
        GridType::Polar => "放射・同心円",
        GridType::Iso => "アイソメトリック",
        GridType::Diamond => "ダイヤモンド",
        GridType::CircleInSquare => "円 in 四角",
        GridType::Brick => "レンガ",
        GridType::Octagon => "八角形＋四角",
        GridType::Trihex => "六角＋三角",
        GridType::Sunburst => "サンバースト",
        GridType::Nested => "入れ子の四角",
        GridType::Overlap => "重なり円",
        GridType::Flower => "フラワー・オブ・ライフ",
        GridType::Rosette => "ロゼット",
        GridType::Rings => "三つの輪",
    }
}

pub fn symmetry_label(sym: Symmetry) -> &'static str {
    match sym {
        Symmetry::None => "なし",
        Symmetry::Horizontal => "左右",
        Symmetry::Vertical => "上下",
        Symmetry::Both => "上下左右",
        Symmetry::Rotate180 => "180°回転",
        Symmetry::Rotate4 => "4回回転",
        Symmetry::Rotate6 => "6回回転",
        Symmetry::Rotate8 => "8回回転",
        Symmetry::Kaleido4 => "万華鏡4",
        Symmetry::Kaleido6 => "万華鏡6",
    }
}

pub fn background_label(bg: Background) -> &'static str {
    match bg {
        Background::Transparent => "透明",
        Background::White => "白",
        Background::Black => "黒",
    }
}
