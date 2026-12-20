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
  - ペン・消しゴムの太さ（1〜5 段階、それぞれ別に記憶。カーソル位置に範囲を表示、対称モードにも対応）
  - 消しゴム＋`Ctrl + クリック`で同じ色のつながりをまとめて消去、範囲選択ツール＋`Ctrl + クリック`で同じ色のつながりを選択
  - 図形ツール：直線・矩形・楕円（ドラッグ中にプレビュー、対称モードにも対応、右ドラッグで消去）
  - 範囲選択ツール：ドラッグで選択し、移動・複製（Ctrl+ドラッグ）・左右/上下反転・90°回転・削除・矢印キーで 1 セル移動
  - コピー / 切り取り / 貼り付け（グリッドに依存しない形で保持するため、別の密度・種別へも貼り付け可能）
  - 下絵画像（PNG / JPEG）を半透明で敷いてなぞり描き（保存・書き出しには含まれません）
  - レイヤー（最大 3 枚）：追加・削除・順序変更・下に統合・表示切替。書き出しは表示中のレイヤーを重ねて出力（旧形式のファイルもそのまま読込可）
  - パレットプリセット 5 種＋自由色、使用色の一括置換
  - 選択中の色に調和する色の提案（補色・類似色・トライアド・明暗）と、最近使った色の履歴
  - 配色バリエーション比較（反転・グレースケール・色相回転・明暗）を並べて見比べ、ワンクリックで適用
  - 10 種の対称モード（左右 / 上下 / 上下左右 / 180°回転 / 4・6・8 回回転 / 万華鏡 4・6）＋キャンバス上の対称ガイド表示
  - 密度を変えても絵の形を保ったまま新しいグリッドへ自動で写し替え（スライダー操作中は劣化なし）
  - グリッド種別の切替時に今の絵を新しい種別へ写すオプション
  - Undo / Redo（塗りに加え、グリッド種別・密度・対称・背景の変更も取り消し可能）
  - カーソル位置中心のホイールズーム、パン、リアルタイム小サイズ・モノクロプレビュー
- **クリーンな保存と書き出し**:
  - ドキュメント JSON の保存／読込、最近使ったファイル一覧、OS 標準設定ディレクトリ（Windows: `%APPDATA%\Grid-Mon\autosave.json`）への自動保存・復元
  - **同色セルのユニオン結合 SVG 書き出し**（`i_overlay` による 1 形状 `<path>` 統合／セル単位出力も選択可）＋ **クリップボード直接コピー**
  - PNG 書き出し（512 / 1024 / 2048 px・`tiny-skia` による直接ラスタライズ）
  - PNG 画像・保存データ（JSON）のクリップボードへのコピー（チャットやデザインツールへそのまま貼り付け可能）
  - SVG / PNG 共通オプション：塗った範囲に合わせた余白トリム（余白 0〜50%）、角丸（0〜50%）、セル間の隙間（0〜40%）
  - SVG は色ごとに `id="color-rrggbb"` を付与し、デザインツールで色単位に扱いやすい形で出力
  - **favicon セット書き出し**：`favicon.ico`（16/32/48/256px 同梱）＋ 16/32/180/192/512/1024px の PNG

## プロジェクト構成

Cargo ワークスペースによるコアと UI の 2 クレート分離構成です。

- `crates/gridmark-core`: 幾何計算・グリッド生成・隣接グラフ・文書状態・SVG/PNG 書き出し（GUI 非依存）
- `crates/gridmark-app`: egui デスクトップ UI（バイナリ名: `grid-mon`）
- `crates/gridmark-cli`: AI・スクリプト向けのコマンドラインツールと MCP サーバー（バイナリ名: `grid-mon-cli`）
- `docs/ai-guide.md`: レシピ（操作スクリプト）の書き方をまとめた AI 向けの説明書（CLI・MCP 向け）
- `docs/ai-chat-prompt.md`: チャット AI にそのまま渡す説明書（レシピの JSON を出力させる）
- `examples/recipes/`: レシピの作例

## ビルドと実行

Rust ツールチェイン（Edition 2024 対応）が必要です。

```powershell
# 単体テストの実行
cargo test --workspace

# 静的解析（Clippy）
cargo clippy --workspace --all-targets

# リリースビルド（target/release/grid-mon.exe と grid-mon-cli.exe を生成）
cargo build --release

# アプリの起動
cargo run --release -p gridmark-app
```

## AI・スクリプトから使う

Grid-Mon の図は、**レシピ**（JSON の操作スクリプト）からも作れます。座標は描画領域に対する
0〜1 の割合で指定するので、グリッドの種類や密度に関係なく同じレシピを使えます。
書き方は [docs/ai-guide.md](docs/ai-guide.md)（`grid-mon-cli guide` でも表示）にまとめています。

```json
{
  "grid": {"type": "square", "density": 10},
  "symmetry": "horizontal",
  "color": "#1e3a8a",
  "ops": [
    {"op": "rect", "from": [0.15, 0.05], "to": [0.5, 0.6]},
    {"op": "ellipse", "from": [0.15, 0.3], "to": [0.85, 0.95]},
    {"op": "text", "legend": {"#": "#facc15"}, "rows": [".##.", "####", ".##."], "region": [0.3, 0.3, 0.7, 0.6]}
  ]
}
```

### チャット AI と組み合わせる（コマンド不要）

MCP やコマンドを使えない AI（ブラウザの ChatGPT や Claude など）でも、アプリだけで使えます。

1. アプリの「ファイル」→「AI のレシピを適用...」を開き、「説明書をコピー」を押す
   （中身は [docs/ai-chat-prompt.md](docs/ai-chat-prompt.md)。ファイルを直接渡しても構いません）
2. チャットに貼り付けて送信し、作りたい図を伝える
3. AI の返答をそのまま欄に貼り付けて「適用」を押す（説明文やコードブロックが混ざっていても JSON を取り出します）
4. 直したいときは「今の図の説明をコピー」でチャットに貼り、修正を頼む

適用は「元に戻す」で取り消せます。既定では白紙から作り直し、チェックを外すと今の図に描き足します。

主な操作: `point`（太さ指定可）/ `line` / `rect` / `ellipse` / `circle` / `bucket` / `text`（文字で描く図）/
`replace_color` / `clear` / `transform`（反転・回転・移動）/ `grid` / `symmetry` / `background` / レイヤー操作

### コマンドライン（`grid-mon-cli`）

```powershell
# レシピから作って、保存ファイルと PNG を書き出す（保存ファイルは Grid-Mon アプリで開ける）
grid-mon-cli apply examples/recipes/shield.json -o shield.json --png shield.png

# 既存の保存ファイルに描き足す
grid-mon-cli apply more.json --base shield.json -o shield.json

# 要約と文字の図を表示（画像を見られない AI でも結果を確かめられる）
grid-mon-cli inspect shield.json

# SVG / PNG に書き出す
grid-mon-cli render shield.json --svg shield.svg --trim
```

### MCP サーバー

`grid-mon-cli mcp` で MCP サーバーとして起動します。Claude Desktop や Claude Code などの MCP クライアントから、
`get_guide` / `new_document` / `open_document` / `apply_recipe` / `render_preview`（プレビュー画像を返す）/
`describe` / `undo` / `save_document` / `export` を使えます。AI が「描く → 画像で確かめる → 直す」を
繰り返して図を作り、最後に保存ファイルを人がアプリで仕上げる、という使い方を想定しています。

Claude Code への登録例（パスはビルドした場所に合わせてください）:

```powershell
claude mcp add grid-mon -- E:\path\to\Gridder\target\release\grid-mon-cli.exe mcp
```

Claude Desktop の設定ファイル（`claude_desktop_config.json`）の例:

```json
{
  "mcpServers": {
    "grid-mon": {
      "command": "E:\\path\\to\\Gridder\\target\\release\\grid-mon-cli.exe",
      "args": ["mcp"]
    }
  }
}
```

### 今後の構想（未実装）

- **アプリとの連携**: アプリで開いているファイルが外部（CLI・MCP）で書き換えられたら自動で読み込み直す（Undo で戻せる形で）。
  AI の作業をアプリでリアルタイムに見ながら、最後は人が手で仕上げられるようにする。
- **アプリ内の「文章で指示」欄**: アプリから Claude API を呼び、文章の指示からレシピを作らせて適用する。
  API キーの管理と利用料金がかかるため、必要になった段階で検討する。

## 操作方法・ショートカット

### マウス操作
- **左クリック / ドラッグ**: 塗る（消しゴム時は消す／バケツ時は連結領域を一括塗り。高速ドラッグ時は自動補間）
- **右ドラッグ / `Alt + 左`**: 消す（バケツ時は連結領域を一括消去）
- **`Shift + 左クリック` / `I + 左クリック`**: スポイト（セルの色を拾う）
- **`Ctrl + 左クリック`**: 消しゴム時は同じ色のつながりをまとめて消去／範囲選択時は同じ色のつながりを選択
- **マウスホイール**（および `Ctrl + ホイール` / ピンチ）: カーソル位置を中心にズームイン／アウト
- **中ボタンドラッグ / `Space + 左ドラッグ`**: キャンバスを移動（パン）
- **中ボタンダブルクリック**: ズーム・位置をリセット

### キーボードショートカット
- `B` / `E` / `F`: 塗る / 消しゴム / バケツ塗り
- `L` / `U` / `O`: 直線 / 矩形 / 楕円
- `M`: 範囲選択ツール
- `H` / `V` / `T` / `Shift + T`: 選択範囲を左右反転 / 上下反転 / 右 90° / 左 90° 回転
- `Delete` / `Esc` / 矢印キー: 選択範囲を削除 / 選択解除 / 1 セル移動
- `Ctrl + A` / `Ctrl + C` / `Ctrl + X` / `Ctrl + V`: 全選択 / コピー / 切り取り / 同じ位置に貼り付け
- `1`〜`9`, `0`: パレットの 1〜10 番の色を選択
- `G`: グリッド線・対称ガイドの表示／非表示
- `S`: 対称モードを順に切替
- `[` / `]`: グリッド密度を `-1` / `+1`
- `,` / `.`: ペンの太さを `-1` / `+1`（消しゴム使用中は消しゴムの太さ）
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
- [image](https://github.com/image-rs/image) (MIT OR Apache-2.0) — 下絵画像（PNG / JPEG）の読み込みに使用
- [serde / serde_json](https://github.com/serde-rs/serde) (MIT OR Apache-2.0)
