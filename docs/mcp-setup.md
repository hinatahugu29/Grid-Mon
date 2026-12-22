# Grid-Mon を MCP で AI につなぐ手順

Grid-Mon の CLI（`grid-mon-cli`）は **MCP サーバー**としても動きます。MCP に対応した AI クライアント
（Claude Code、Claude Desktop、Cursor、VS Code の Copilot、Codex CLI、Gemini CLI など）に登録すると、
AI が Grid-Mon の図を作る・画像を取り込む・プレビューで確かめる・保存する、を自分で行えるようになります。

この文書は、人が AI クライアントへつなぐための手順書です。AI が読むレシピの書き方は
[ai-guide.md](ai-guide.md)（MCP の `get_guide` で AI 自身が読みます）にあります。

- [1. 準備](#1-準備)
- [2. クライアントごとの登録](#2-クライアントごとの登録)
- [3. つながったか確かめる](#3-つながったか確かめる)
- [4. 使えるツール](#4-使えるツール)
- [5. アプリと組み合わせる](#5-アプリと組み合わせる)
- [6. サーバーの性質（知っておくこと）](#6-サーバーの性質知っておくこと)
- [7. うまくいかないとき](#7-うまくいかないとき)
- [8. MCP を使えない AI の場合](#8-mcp-を使えない-ai-の場合)

## 1. 準備

1. `grid-mon-cli.exe` を用意します。
   - **配布パッケージ（zip）を受け取った場合**: 展開したフォルダーにある `grid-mon-cli.exe` を使います。ビルドは不要です。
   - **ソースから使う場合**: リリースビルドを作ります（Rust が必要です）。

     ```powershell
     cargo build --release
     ```

2. 実行ファイルの**絶対パス**を控えます。以下の例では次のパスとします。自分の場所に置き換えてください
   （配布パッケージなら、例えば `C:\Tools\Grid-Mon\grid-mon-cli.exe`）。

   ```text
   E:\path\to\Grid-Mon\target\release\grid-mon-cli.exe
   ```

   `target\release` から別の場所（例: `C:\Tools\grid-mon-cli.exe`）へコピーして使っても構いません。
   1 ファイルだけで動きます。ビルドし直すたびに上書きされる場所を指すより、コピーした場所を登録するほうが、
   ビルド中に AI クライアントが exe をつかんでいて上書きできない、という問題を避けられます。

3. 動くか確かめます。使い方が表示されれば準備完了です。

   ```powershell
   E:\path\to\Grid-Mon\target\release\grid-mon-cli.exe help
   ```

MCP サーバーとしての起動コマンドは、どのクライアントでも共通で **`grid-mon-cli.exe mcp`** です
（通信は標準入出力。ネットワークのポートは開きません）。

## 2. クライアントごとの登録

登録名はどれも `grid-mon` にしています（好きな名前で構いません）。
JSON の中では Windows のパスの `\` を **`\\` と 2 つ重ねて**書きます（`/` で書いても動きます）。

### Claude Code

ターミナルで次を実行します。`--` の後ろが起動コマンドです。

```powershell
claude mcp add --scope user grid-mon -- E:\path\to\Grid-Mon\target\release\grid-mon-cli.exe mcp
```

- `--scope user` はどのフォルダーで起動しても使える登録です。省くと、今いるフォルダーだけで使える登録になります。
- 確認は `claude mcp list`、削除は `claude mcp remove grid-mon` です。

### Claude Desktop

設定ファイル `claude_desktop_config.json` に追記します。アプリの「設定」→「開発者」→「設定を編集」から開くのが確実です
（通常の場所は `%APPDATA%\Claude\claude_desktop_config.json`）。

```json
{
  "mcpServers": {
    "grid-mon": {
      "command": "E:\\path\\to\\Grid-Mon\\target\\release\\grid-mon-cli.exe",
      "args": ["mcp"]
    }
  }
}
```

ほかのサーバーがすでに書かれているときは、`"mcpServers"` の中に `"grid-mon": {...}` を足します。
保存したら **Claude Desktop を完全に終了して起動し直します**（ウィンドウを閉じるだけでは通知領域に残っていることがあります）。

### Cursor

すべてのプロジェクトで使うなら `%USERPROFILE%\.cursor\mcp.json`、特定のプロジェクトだけなら
そのフォルダーの `.cursor\mcp.json` に書きます。書き方は Claude Desktop と同じです。

```json
{
  "mcpServers": {
    "grid-mon": {
      "command": "E:\\path\\to\\Grid-Mon\\target\\release\\grid-mon-cli.exe",
      "args": ["mcp"]
    }
  }
}
```

Cursor の設定画面の MCP の欄で、`grid-mon` が有効になっていることを確かめます。

### VS Code（GitHub Copilot のエージェント）

ワークスペースの `.vscode\mcp.json` に書きます。**一番外側のキーが `servers`** で、`type` が必要な点がほかと違います。

```json
{
  "servers": {
    "grid-mon": {
      "type": "stdio",
      "command": "E:\\path\\to\\Grid-Mon\\target\\release\\grid-mon-cli.exe",
      "args": ["mcp"]
    }
  }
}
```

ファイルを開くとサーバーの上に「起動」などの表示が出ます。Copilot Chat をエージェントモードにし、
ツールの一覧に grid-mon のツールが入っていることを確かめます。

### Codex CLI

`%USERPROFILE%\.codex\config.toml` に追記します。TOML ではパスを `'...'`（単一引用符）で囲むと `\` をそのまま書けます。

```toml
[mcp_servers.grid-mon]
command = 'E:\path\to\Grid-Mon\target\release\grid-mon-cli.exe'
args = ["mcp"]
```

コマンドで登録することもできます。

```powershell
codex mcp add grid-mon -- E:\path\to\Grid-Mon\target\release\grid-mon-cli.exe mcp
```

### Gemini CLI

`%USERPROFILE%\.gemini\settings.json`（プロジェクトだけなら `.gemini\settings.json`）の `mcpServers` に追記します。

```json
{
  "mcpServers": {
    "grid-mon": {
      "command": "E:\\path\\to\\Grid-Mon\\target\\release\\grid-mon-cli.exe",
      "args": ["mcp"]
    }
  }
}
```

確認は `gemini mcp list` です。

### そのほかのクライアント

「標準入出力（stdio）で起動するローカルの MCP サーバー」を登録できるクライアントなら使えます。
コマンドに `grid-mon-cli.exe` の絶対パス、引数に `mcp` を指定してください。
対応しているプロトコルのバージョンは `2025-06-18`、`2025-03-26`、`2024-11-05` です。

各クライアントの設定の書き方は更新されることがあります。うまくいかないときは、そのクライアントの公式ドキュメントで
MCP の設定方法を確かめてください。

## 3. つながったか確かめる

AI クライアントを起動し直してから、チャットで次のように頼みます。

> grid-mon のツールで、まず get_guide を読んでから、六角形グリッド・密度 16・万華鏡6 で雪の結晶のマークを作って、
> プレビューを見せてください。できたら `C:\Users\自分\Desktop\snow.json` に保存してください。

うまくいくと、AI が `get_guide` → `new_document` → `apply_recipe` → `render_preview` → `save_document` の順に
ツールを使い、プレビュー画像を見せてくれます。保存したファイルは Grid-Mon アプリで開けます。

クライアントを通さずにサーバー単体の動作を確かめるには、PowerShell で次を実行します。
`{"jsonrpc":"2.0","id":1,"result":{...}}` と `{"jsonrpc":"2.0","id":2,"result":{"tools":[...]}}` の 2 行が返れば正常です。

```powershell
'{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}', '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' | E:\path\to\Grid-Mon\target\release\grid-mon-cli.exe mcp
```

### 頼み方の例

- 「Grid-Mon で、左右対称の盾のロゴを紺と金の 2 色で作って。四角グリッド・密度 12」
- 「この画像（パス）を trace_image で四角・密度 128・6 色に取り込んで、右下に白い星を描き足して」
- 「画像生成で、白背景・フラットな配色の狐の顔を作って、それを六角形グリッド・密度 64・5 色で Grid-Mon に取り込んで」
  （画像生成と MCP の両方を使える AI の場合）
- 「今の図を PNG 2048px で `...\fox.png` に書き出して、保存ファイルも `...\fox.json` に保存して」

## 4. 使えるツール

| ツール | 内容 |
|---|---|
| `get_guide` | レシピの書き方の説明書を返す（AI が最初に読む） |
| `new_document` | 新しい文書にする（グリッドの種類・密度・対称・背景を指定可） |
| `open_document` | 保存ファイル（JSON）を開いて作業中の文書にする |
| `apply_recipe` | レシピ（描く操作の並び）を適用する。結果の要約と文字の図を返す（`preview` で画像も） |
| `compare_recipes` | 複数の案（レシピ 1〜6 個）を試しに適用した比較画像（番号付き）と各案の要約を返す。作業中の文書は変えない |
| `trace_image` | 画像（PNG / JPEG / WebP / BMP、パスか Base64）をグリッドへトレースする。要約とプレビュー画像を返す |
| `render_preview` | プレビュー画像（PNG）と要約を返す（サイズ・トリム・外殻スムージング・角丸・面取り・隙間などを指定可） |
| `describe` | 要約（グリッド・使用色・範囲・レイヤー）と文字の図を返す |
| `undo` | 直前の `new_document` / `open_document` / `apply_recipe` / `trace_image` を取り消す |
| `redo` | 直前の `undo` をやり直す |
| `save_document` | Grid-Mon アプリで開ける保存ファイル（JSON）に書き出す |
| `export` | SVG / PNG / favicon 一式 / バリエーション一式（`kit`: カラー・白地・単色の黒・単色の白・黒地に白）に書き出す（PNG サイズ・トリム・外殻スムージング・角丸・面取り・隙間・レイヤー別 SVG 等を指定可） |

基本の流れは「`new_document`（または `open_document` / `trace_image`）→ `apply_recipe` を少しずつ →
`render_preview` で確かめる → `save_document` / `export`」です。

## 5. アプリと組み合わせる

AI が作った図を、人が Grid-Mon アプリで仕上げる使い方を想定しています。

1. AI に `save_document` で保存してもらう（例: `...\logo.json`）
2. そのファイルを Grid-Mon アプリで開く
3. 続けて AI に描き足してもらう場合は、AI に `open_document` で同じファイルを開き直してもらうか、
   作業中の文書のまま描き足して、同じパスに `save_document` してもらう
4. アプリは開いているファイルが外から書き換わると**自動で読み込み直します**（元に戻すで直前の状態へ戻せます）。
   アプリ側に保存していない編集があるときは、読み込むか今の編集を残すかを確認します

アプリで手直ししたら、アプリで保存してから AI に `open_document` で開き直してもらうと、手直しを引き継げます。
AI の作業中の文書とアプリの画面は自動では同期しません（ファイルを介してやり取りします）。

## 6. サーバーの性質（知っておくこと）

- **作業中の文書は 1 つ**で、メモリ上にだけあります。AI クライアントを終了・再起動すると、保存していない作業は消えます。
  区切りのよいところで `save_document` するよう AI に頼んでください。
- **元に戻せるのは最大 50 回（メモリ上限 128 MiB）まで**です（`undo` / `redo`）。
- **パスは絶対パスで指定**してください。相対パスは、AI クライアントがサーバーを起動したときのフォルダーが基準になり、
  どこに保存されたか分かりにくくなります。
- サーバーはファイルの読み書きだけを行い、ネットワークには接続しません。読み書きするのは、AI が指定したパスだけです。
- **読み書きできるフォルダーを制限できます**。起動の引数に `--workspace-root <フォルダー>` を付けるか、
  環境変数 `GRID_MON_WORKSPACE_ROOT` を設定すると、そのフォルダーの外にあるファイルの読み書きを断ります
  （両方あるときは引数が優先。指定しなければ制限なし）。制限中の相対パスは、そのフォルダーが基準になります。
  フォルダーは先に作っておいてください。設定ファイルでの例:

  ```json
  "args": ["mcp", "--workspace-root", "C:\\Users\\自分\\Documents\\Grid-Mon"]
  ```
- 読み込める画像は 64 MiB まで・一辺 16384 px まで、書き出す PNG は一辺 8192 px までです。
- 1.5.0 で保存したファイルはそのまま開けます。逆に、1.6.0 以降で保存したファイルを 1.5.0 以前で開くと、
  作図ガイドで切り分けたマスの塗りは表示されません。アプリと `grid-mon-cli` は同じ版をそろえて使ってください。
- 密度の上限は種類ごとに異なります（四角・六角形・放射・レンガは 256）。高密度の図はプレビュー画像で確かめるのが確実です
  （文字の図は最大 48×48 の要約になります）。

## 7. うまくいかないとき

| 症状 | 確かめること |
|---|---|
| ツールの一覧に grid-mon が出ない | パスが正しいか（JSON では `\\`）、JSON の書式が正しいか（末尾のカンマ不可）、クライアントを完全に再起動したか |
| 「起動に失敗」「接続が切れた」と出る | 1 章の 3 の `help` が動くか。exe を別の場所へ移していないか |
| `cargo build` で exe を上書きできない | AI クライアントがサーバーを起動したままです。クライアントを終了するか、登録先を `target\release` 以外にコピーした exe にする |
| exe を作り直したのに新しいツールが出ない | AI クライアントを再起動する（起動済みのサーバーは古いまま） |
| 「許可されたディレクトリ外のパス」と出る | `--workspace-root`（または `GRID_MON_WORKSPACE_ROOT`）で指定したフォルダーの中のパスを使う |
| 保存したファイルが見つからない | 相対パスで保存していないか。AI に絶対パスで保存し直してもらう |
| `open_document` で「これはレシピ」と出る | レシピの JSON は保存ファイルではありません。中身を `apply_recipe` に渡してもらう |
| 指定したはずの項目が効かない | 結果の「警告」を見る。綴り間違いなどの知らない項目は無視して警告を出します |
| 画像のトレースで何も塗られない | 白い背景だけの画像では `ignore_white` を false にする。画像のパスが正しいか |
| 日本語のパスで失敗する | まず英数字だけのパスで試す。クライアントによってはパスの受け渡しで文字化けすることがある |

サーバーは標準出力を通信に使うため、ログやエラーは標準エラーへ出します。クライアントのログ表示（MCP のログ）で確認できます。

## 8. MCP を使えない AI の場合

ブラウザの ChatGPT や Claude など、手元で動かす MCP サーバーをつなげない AI では、アプリの
「ファイル」→「AI のレシピを適用...」を使います（コマンドも MCP も不要）。

1. 「説明書をコピー」を押してチャットに貼り付け、作りたい図を伝える
2. AI が返したレシピ（JSON）をアプリの欄に貼り付けて「適用」
3. 直したいときは「今の図の説明をコピー」でチャットに貼り、修正を頼む

画像生成 AI の絵は、アプリの「下絵」→「画像を読み込む...」→「グリッドへ自動トレース」で取り込めます。
詳しくは [README](../README.md) の「AI・スクリプトから使う」を見てください。
