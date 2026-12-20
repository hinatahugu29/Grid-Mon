# Grid-Mon

幾何学的なグリッドのセルを塗っていくことで、ロゴマークやアイコン・紋章を試作できる、完全ローカル動作の高速デスクトップアプリです。
AI（チャット AI・MCP 対応の AI・画像生成 AI）と組み合わせて図を作ることもできます。

現在の版: 1.3.0（`grid-mon-cli --version` で確認できます）

## はじめかた

**動作環境**: Windows 10 / 11（64 ビット）。開発と動作確認は Windows で行っています
（コードは macOS・Linux 向けにもビルドできる構成ですが、動作は確認していません）。

### 配布パッケージを使う（ビルド不要）

配布用の zip（`Grid-Mon-<版>-windows-x64.zip`）を受け取った場合は、展開して次を使います。インストールは不要です。

| ファイル | 内容 |
|---|---|
| `grid-mon.exe` | アプリ本体（ダブルクリックで起動） |
| `grid-mon-cli.exe` | コマンドラインツール・MCP サーバー（AI と組み合わせるとき） |
| `README.md`、`docs\` | この説明と、AI 向け・MCP 接続の手順書 |
| `LICENSE` | ライセンス（MIT） |
| `THIRD-PARTY-LICENSES.txt` | 組み込んでいる外部ライブラリのライセンス一覧 |
| `examples\recipes\` | レシピの作例 |

設定と自動保存は `%APPDATA%\Grid-Mon\` に保存されます。削除するときは展開したフォルダーとこのフォルダーを消すだけです。

配布パッケージは、ソースから `scripts\package.ps1` で作れます（下記「ビルドと実行」）。

### ソースからビルドする

[Rust](https://www.rust-lang.org/ja/tools/install)（Edition 2024 対応の版）を入れてから、下記「ビルドと実行」の手順でビルドします。

### ドキュメント一覧

| 文書 | 読む人 | 内容 |
|---|---|---|
| この README | 使う人・開発する人 | 機能、ビルド、AI との組み合わせ方の概要、ショートカット |
| [docs/mcp-setup.md](docs/mcp-setup.md) | AI につなぐ人 | Claude Code・Claude Desktop・Cursor・VS Code・Codex CLI・Gemini CLI への MCP 登録手順と、うまくいかないときの対処 |
| [docs/ai-chat-prompt.md](docs/ai-chat-prompt.md) | チャット AI | そのまま貼り付けて渡す説明書。AI がレシピ（JSON）を返すようになる（アプリの「説明書をコピー」と同じ中身） |
| [docs/ai-guide.md](docs/ai-guide.md) | MCP・CLI を使う AI | レシピの書き方・画像トレースの詳しい説明書（MCP の `get_guide`、`grid-mon-cli guide` と同じ中身） |
| [examples/recipes/](examples/recipes/) | 人・AI | レシピの作例（アプリのギャラリーにも入っている） |

## 主な特徴

- **完全ローカル・オフライン動作**: アカウント不要、外部通信なし、単一バイナリ（`grid-mon.exe`）で軽快に動作
- **高速なキャンバス描画**: Rust + egui（wgpu バックエンド）＋三角形分割メッシュキャッシュ＋空間インデックス
- **17 種のグリッド（密度 3〜256、AI 向け高解像度・モザイク画対応）**:
  - タイル: 四角 / 四角＋対角線 / 三角形 / 六角形 / 放射・同心円 / アイソメトリック（立体・3D風） / ダイヤモンド（45°回転） / 円 in 四角（バウハウス系） / レンガ / 八角形＋四角
  - 円・作図線: 六角＋三角（カゴメ） / サンバースト / 入れ子の四角 / 重なり円 / フラワー・オブ・ライフ / ロゼット / 三つの輪 — 線や円が切り取った領域をそのままマスにする汎用エンジン（`arrangement.rs`、`i_overlay` の切り分け機能を利用）で生成。密度の上限は種類ごとに 32〜96
  - ロゴ向けの低〜中密度（3〜24）に加え、AI 作図・精密トレース向けの **32 / 48 / 64 / 96**、画像に近いモザイク画向けの **128 / 192 / 256** のプリセットを用意（対数スライダー＋最大 1600% ズーム対応）
  - 密度の上限は種類ごとに 32〜256（セル数がおおむね 7 万以下に収まるよう設定。四角・六角形・放射・レンガは 256）。高密度でも操作が重くならないよう、塗りの描画メッシュは変更時だけ作り直し、仕上がりプレビューは変更が落ち着いてから別スレッドで作成。密度 65 以上へのスライダー操作は、手を離したときに適用
  - 高密度の制限: 密度を変えるたびにグリッドの作り直しと絵の写し替えで 0.5〜1 秒ほど止まる／密度 256 を全面に塗った保存ファイルは約 3 MB
- **直感的な塗り・編集・確認機能**:
  - クリック／補間ドラッグ塗り、消しゴム、バケツ塗り（フラッドフィル）、スポイト
  - ペン・消しゴムの太さ（1〜5 段階、それぞれ別に記憶。カーソル位置に範囲を表示、対称モードにも対応）
  - 消しゴム＋`Ctrl + クリック`で同じ色のつながりをまとめて消去、範囲選択ツール＋`Ctrl + クリック`で同じ色のつながりを選択
  - 図形ツール：直線・矩形・楕円（ドラッグ中にプレビュー、対称モードにも対応、右ドラッグで消去）
  - 範囲選択ツール：ドラッグで選択し、移動・複製（Ctrl+ドラッグ）・左右/上下反転・90°回転・削除・矢印キーで 1 セル移動
  - コピー / 切り取り / 貼り付け（グリッドに依存しない形で保持するため、別の密度・種別へも貼り付け可能）
  - 下絵画像（PNG / JPEG / WebP / BMP、ファイル選択・ドラッグ＆ドロップ・`Ctrl+Shift+V` クリップボード直接貼り付け対応）を半透明で敷いて拡大率・位置を微調整＋**ワンクリック自動グリッド化（Oklab 知覚色空間トレース）**（減色数指定・白背景除外・選択中パレット合わせ対応。下絵は保存・書き出しには含まれません）
  - レイヤー（最大 3 枚）：追加・削除・順序変更・下に統合・表示切替。書き出しは表示中のレイヤーを重ねて出力（旧形式のファイルもそのまま読込可）
  - パレットプリセット 5 種＋**カスタムパレット保存・削除**＋自由色、使用色の一括置換
  - 選択中の色に調和する色の提案（補色・類似色・トライアド・明暗）と、最近使った色の履歴
  - 配色バリエーション比較（反転・グレースケール・色相回転・明暗）を並べて見比べ、ワンクリックで適用
  - **ランダム案生成（アイデア出し）**：現在のグリッド・対称・パレットから 9 案を自動生成して比較・適用
  - **テンプレートギャラリー**：盾・雪の結晶・太陽・立体キューブ・バウハウス・ダイヤモンド星章などの作例からワンクリックで開始
  - **案の比較（スナップショット）**：試作中の案を最大 12 件保存してサムネイルで並べて比較・切替
  - 10 種の対称モード（左右 / 上下 / 上下左右 / 180°回転 / 4・6・8 回回転 / 万華鏡 4・6）＋キャンバス上の対称ガイド表示
  - 密度を変えても絵の形を保ったまま新しいグリッドへ自動で写し替え（スライダー操作中は劣化なし）
  - グリッド種別の切替時に今の絵を新しい種別へ写すオプション（**全レイヤー対応**）
  - Undo / Redo（塗りに加え、グリッド種別・密度・対称・背景の変更も取り消し可能）
  - カーソル位置中心のホイールズーム（最大 1600%）、パン、**リアルタイム仕上がりプレビュー（角丸・隙間・トリム反映）＋アイコン枠（正方形/角丸/円形）・ロゴ＋テキストのロックアッププレビュー**
  - **ドラッグ＆ドロップ読込**（保存 JSON・AI レシピ・下絵画像）と、**外部変更の自動再読み込み（ライブリロード）**（CLI・MCP での編集を Undo 可能な形で自動反映。未保存の編集があるときは、読み込むか今の編集を残すかを確認）
  - Undo 履歴は件数（100）に加えてメモリ量（128 MiB）でも上限を設け、高解像度・複数レイヤーでも使い過ぎない
- **クリーンな保存と書き出し**:
  - ドキュメント JSON の保存／読込、最近使ったファイル一覧、OS 標準設定ディレクトリ（Windows: `%APPDATA%\Grid-Mon\autosave.json`）への自動保存・復元
  - **同色セルのユニオン結合 SVG 書き出し**（`i_overlay` による 1 形状 `<path>` 統合／セル単位出力も選択可）＋ **クリップボード直接コピー**
  - PNG 書き出し（512 / 1024 / 2048 / 4096 px・`tiny-skia` による直接ラスタライズ）
  - PNG 画像・保存データ（JSON）のクリップボードへのコピー（チャットやデザインツールへそのまま貼り付け可能）
  - **本格フィレット・面取りツール (`C`) とキャンバス表示 (`K`)**：結合図形の角を真円アーク（3次ベジェ）または斜め面取り（C面）で最大 4 マス分まで加工。全体設定（すべて / 外角のみ / 内角のみ）に加え、特定の角をドラッグして個別に半径指定・対称連動も可能。書き出し設定・個別角設定も文書 JSON に保存
  - SVG / PNG 共通オプション：同色セル結合（SVG / PNG 両対応）、塗った範囲に合わせた余白トリム（余白 0〜50%）、フィレット／面取り（0〜400%）、セル間の隙間（0〜40%）、SVG のレイヤー別 `<g>` グループ出力
  - `grid-mon.exe <ファイルパス>` の起動引数対応（保存 JSON・レシピ・画像を直接開ける）と公式アプリアイコン埋め込み
  - SVG は色ごとに `id="color-rrggbb"` を付与し、デザインツールで色単位に扱いやすい形で出力
  - **favicon セット書き出し**：`favicon.ico`（16/32/48/256px 同梱）＋ 16/32/180/192/512/1024px の PNG

## プロジェクト構成

Cargo ワークスペースによる 3 クレート構成です（GUI に依存しないコアを、アプリと CLI が共有）。

- `crates/gridmark-core`: 幾何計算・グリッド生成・隣接グラフ・文書状態・SVG/PNG 書き出し（GUI 非依存）
- `crates/gridmark-app`: egui デスクトップ UI（バイナリ名: `grid-mon`）
- `crates/gridmark-cli`: AI・スクリプト向けのコマンドラインツールと MCP サーバー（バイナリ名: `grid-mon-cli`）
- `docs/ai-guide.md`: レシピ（操作スクリプト）の書き方をまとめた AI 向けの説明書（CLI・MCP 向け）
- `docs/ai-chat-prompt.md`: チャット AI にそのまま渡す説明書（レシピの JSON を出力させる）
- `docs/mcp-setup.md`: AI クライアントに MCP サーバーとして登録する手順書（人向け）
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

# 配布パッケージ（dist\Grid-Mon-<版>-windows-x64.zip）を作る（リリースビルド・テストも行う）
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
```

## AI・スクリプトから使う

使う AI や目的に合わせて、次の 3 通りから選びます。

| 使い方 | 向いている場面 | 必要なもの | 手順 |
|---|---|---|---|
| チャット AI に説明書を渡す | ブラウザの ChatGPT・Claude・Gemini など、MCP を使えない AI | アプリだけ | [チャット AI と組み合わせる](#チャット-ai-と組み合わせるコマンド不要) |
| MCP でつなぐ | Claude Code・Claude Desktop・Cursor・VS Code など、MCP 対応の AI。AI が描く → 画像で確かめる → 直す、を自分で繰り返せる | `grid-mon-cli.exe` | [docs/mcp-setup.md](docs/mcp-setup.md) |
| コマンドライン | スクリプトでの一括処理、ターミナルを使える AI エージェント | `grid-mon-cli.exe` | [コマンドライン](#コマンドラインgrid-mon-cli) |

画像生成 AI の絵を取り込むときは、どの方法でも[画像のトレース](#画像生成-ai-と組み合わせるモザイク画トレース)を使えます。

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

### 画像生成 AI と組み合わせる（モザイク画・トレース）

画像生成 AI の絵を、グリッドの図に落とし込めます。

1. 画像生成 AI で絵を作り、PNG / JPEG / WebP / BMP で保存する（または画像をコピーしてアプリ上で `Ctrl + Shift + V` で直接貼り付けも可。正方形・はっきりした色・単純な背景ほどきれいに落とし込めます）
2. 密度を決める（ロゴ風なら 24〜64、画像に近いモザイク画なら 128〜256。四角・六角形が最も細かくできます）
3. 右パネルの「下絵」→「画像を読み込む」（またはキャンバスへドラッグ＆ドロップ）
4. 色数（そのまま / 2〜16）・白背景を除外・パレットに合わせる、を選んで「グリッドへ自動トレース」
5. 気になるところを手で直して書き出す。トレースは「元に戻す」で取り消せます

色数を絞る（4〜8）とロゴ・ポスター風に、「そのまま」にすると写真に近い仕上がりになります。
トレースした図をチャット AI や MCP に渡して、さらに描き足してもらうこともできます。

同じトレースは CLI（`grid-mon-cli trace`）と MCP（`trace_image`）からも使えます。
画像生成と MCP の両方を使える AI なら、「絵を作る → グリッドへトレース → プレビューで確かめて描き足す」までを通しで行えます。

### チャット AI と組み合わせる（コマンド不要）

MCP やコマンドを使えない AI（ブラウザの ChatGPT や Claude など）でも、アプリだけで使えます。

1. アプリの「ファイル」→「AI のレシピを適用...」を開き、「説明書をコピー」を押す
   （中身は [docs/ai-chat-prompt.md](docs/ai-chat-prompt.md)。ファイルを直接渡しても構いません）
2. チャットに貼り付けて送信し、作りたい図を伝える
3. AI の返答をそのまま欄に貼り付けて「適用」を押す（説明文やコードブロックが混ざっていても JSON を取り出します）
4. 直したいときは「今の図の説明をコピー」でチャットに貼り、修正を頼む

適用は「元に戻す」で取り消せます。既定では白紙から作り直し、チェックを外すと今の図に描き足します。

主な操作: `point`（太さ指定可）/ `line` / `rect` / `ellipse` / `circle` / `bucket` / `text`（文字で描く図）/
`replace_color` / `clear` / `transform`（反転・回転・移動）/ `grid` / `symmetry` / `background` / `export`（角丸・面取り・隙間など）/ レイヤー操作

### コマンドライン（`grid-mon-cli`）

```powershell
# レシピから作って、保存ファイルと PNG を書き出す（保存ファイルは Grid-Mon アプリで開ける）
grid-mon-cli apply examples/recipes/shield.json -o shield.json --png shield.png

# 既存の保存ファイルに描き足す
grid-mon-cli apply more.json --base shield.json -o shield.json

# 要約と文字の図を表示（画像を見られない AI でも結果を確かめられる）
grid-mon-cli inspect shield.json

# SVG / PNG に書き出す（--size で PNG の一辺、--trim で塗った範囲に切り抜き）
grid-mon-cli render shield.json --svg shield.svg --png shield.png --size 2048 --trim

# 画像をグリッドへトレースする（色数 6・白背景は塗らない。--palette で色を指定、--new-layer で別レイヤー）
grid-mon-cli trace art.png --type square --density 128 --colors 6 -o art.json --png art_grid.png

# 警告（読めない色・範囲外の座標など）があれば終了コード 2 で止める（自動処理向け）
grid-mon-cli apply recipe.json -o out.json --strict
```

### MCP サーバー

`grid-mon-cli mcp` で MCP サーバーとして起動します。Claude Desktop や Claude Code などの MCP クライアントから、
`get_guide` / `new_document` / `open_document` / `apply_recipe` / `trace_image`（画像をグリッドへトレース）/
`render_preview`（プレビュー画像を返す）/ `describe` / `undo` / `redo` / `save_document` / `export`（SVG / PNG / favicon 一式、角丸・面取り・隙間・レイヤーグループ対応）を使えます。
Claude Code・Claude Desktop・Cursor・VS Code・Codex CLI・Gemini CLI への登録方法、つながったかの確かめ方、
うまくいかないときの対処は **[docs/mcp-setup.md](docs/mcp-setup.md)** にまとめています。

AI が「描く → 画像で確かめる → 直す」を繰り返して図を作り、最後に保存ファイルを人がアプリで仕上げる、という使い方を想定しています。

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
- `C`: 角丸（フィレット）ツール（角をドラッグで半径調整、クリックで丸/直角切替、Alt+クリックで丸/面取り切替、右クリックで個別設定リセット）
- `K`: キャンバスに角丸・仕上がり表示を切替
- `Ctrl + Shift + V`: クリップボードの画像を下絵として直接貼り付け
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

## ライセンス

MIT ライセンスです。全文は [LICENSE](LICENSE) を見てください（Copyright (c) 2026 hinatahugu29）。

exe に組み込んでいる外部ライブラリ（約 200 個。MIT・Apache-2.0・BSD・ISC・Zlib・Unicode、同梱フォントの OFL・Ubuntu Font License）の
著作権表示とライセンス文は [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt) にまとめています。配布するときはこのファイルも同梱してください
（`scripts\package.ps1` は自動で同梱します）。依存ライブラリを変えたら、次のコマンドで作り直します。

```powershell
cargo install --locked cargo-about --features cli   # 初回だけ
cargo about generate --fail about.hbs -o THIRD-PARTY-LICENSES.txt
```

## クレジット・主な依存ライブラリ

- [egui / eframe](https://github.com/emilk/egui) (MIT OR Apache-2.0)
- [i_overlay](https://github.com/iShape-Rust/iOverlay) (MIT OR Apache-2.0) — 同色セルのポリゴンユニオン演算に使用
- [tiny-skia](https://github.com/linebender/tiny-skia) (BSD-3-Clause) — PNG ラスタライズに使用
- [rfd](https://github.com/PolyMeilex/rfd) (MIT) — ネイティブファイルダイアログに使用
- [image](https://github.com/image-rs/image) (MIT OR Apache-2.0) — 下絵画像（PNG / JPEG / WebP / BMP）の読み込みに使用
- [arboard](https://github.com/1Password/arboard) (MIT OR Apache-2.0) — クリップボードからの下絵画像貼り付けに使用
- [serde / serde_json](https://github.com/serde-rs/serde) (MIT OR Apache-2.0)
