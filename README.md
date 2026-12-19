# Grid-Mon

幾何学的なグリッドのセルを塗っていくことで、ロゴマークやアイコン・紋章を試作できる、完全ローカル動作の高速デスクトップアプリです。

## 主な特徴

- **完全ローカル・オフライン動作**: アカウント不要、外部通信なし、単一バイナリ（`grid-mon.exe`）で軽快に動作
- **高速なキャンバス描画**: Rust + egui（wgpu バックエンド）＋三角形分割メッシュキャッシュ＋空間インデックス
- **8 種のグリッド（密度 3〜24）**:
  - 四角 / 四角＋対角線 / 三角形 / 六角形 / 放射・同心円
  - アイソメトリック（立体・3D風） / ダイヤモンド（45°回転） / 円 in 四角（バウハウス系）
- **直感的な塗り・編集・確認機能**:
  - クリック／補間ドラッグ塗り、消しゴム、バケツ塗り（フラッドフィル）、スポイト
  - パレットプリセット 5 種＋自由色、使用色の一括置換、5 種の対称モード、Undo / Redo
  - カーソル位置中心のホイールズーム、パン、リアルタイム小サイズ・モノクロプレビュー
- **クリーンな保存と書き出し**:
  - ドキュメント JSON の保存／読込、OS 標準設定ディレクトリ（Windows: `%APPDATA%\Grid-Mon\autosave.json`）への自動保存・復元
  - **同色セルのユニオン結合 SVG 書き出し**（`i_overlay` による 1 形状 `<path>` 統合／セル単位出力も選択可）＋ **クリップボード直接コピー**
  - PNG 書き出し（512 / 1024 / 2048 px・`tiny-skia` による直接ラスタライズ）

## プロジェクト構成

Cargo ワークスペースによるコアと UI の 2 クレート分離構成です。

- `crates/gridmark-core`: 幾何計算・グリッド生成・隣接グラフ・文書状態・SVG/PNG 書き出し（GUI 非依存）
- `crates/gridmark-app`: egui デスクトップ UI（バイナリ名: `grid-mon`）

## ビルドと実行

Rust ツールチェイン（Edition 2024 対応）が必要です。

```powershell
# 単体テストの実行
cargo test --workspace

# 静的解析（Clippy）
cargo clippy --workspace --all-targets

# リリースビルド（target/release/grid-mon.exe を生成）
cargo build --release

# アプリの起動
cargo run --release
```

## 操作方法・ショートカット

### マウス操作
- **左クリック / ドラッグ**: 塗る（消しゴム時は消す／バケツ時は連結領域を一括塗り。高速ドラッグ時は自動補間）
- **右ドラッグ / `Alt + 左`**: 消す（バケツ時は連結領域を一括消去）
- **`Shift + 左クリック` / `I + 左クリック`**: スポイト（セルの色を拾う）
- **マウスホイール**（および `Ctrl + ホイール` / ピンチ）: カーソル位置を中心にズームイン／アウト
- **中ボタンドラッグ / `Space + 左ドラッグ`**: キャンバスを移動（パン）
- **中ボタンダブルクリック**: ズーム・位置をリセット

### キーボードショートカット
- `B` / `E` / `F`: 塗る / 消しゴム / バケツ塗り
- `1`〜`9`, `0`: パレットの 1〜10 番の色を選択
- `G`: グリッド線の表示／非表示
- `S`: 対称モードを順に切替
- `[` / `]`: グリッド密度を `-1` / `+1`
- `Tab`: 背景を順に切替（透明 / 白 / 黒）
- `+` / `-`: 段階ズームイン / アウト
- `R` / `Ctrl + 0`: ズーム・位置をリセット
- `Ctrl + Z` / `Ctrl + Shift + Z`（`Ctrl + Y`）: 元に戻す / やり直す
- `Ctrl + N` / `Ctrl + O`: 新規作成 / 開く
- `Ctrl + S` / `Ctrl + Shift + S`: 保存 / 名前を付けて保存
- `Ctrl + E`: SVG 書き出し
- `Ctrl + Shift + C`: SVG をクリップボードへコピー
- `F1` / `?`: アプリ内でショートカット一覧を表示

## クレジット・主な依存ライブラリ

- [egui / eframe](https://github.com/emilk/egui) (MIT OR Apache-2.0)
- [i_overlay](https://github.com/iShape-Rust/iOverlay) (MIT OR Apache-2.0) — 同色セルのポリゴンユニオン演算に使用
- [tiny-skia](https://github.com/linebender/tiny-skia) (BSD-3-Clause) — PNG ラスタライズに使用
- [rfd](https://github.com/PolyMeilex/rfd) (MIT) — ネイティブファイルダイアログに使用
- [serde / serde_json](https://github.com/serde-rs/serde) (MIT OR Apache-2.0)
