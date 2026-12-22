# Grid-Mon レシピガイド（AI 向け）

Grid-Mon は、幾何学的なグリッドのマスを塗ってロゴやマークを作るツールです。
このガイドでは、**レシピ**（操作スクリプト、JSON）で図を作る方法を説明します。
レシピは `grid-mon-cli apply` か、MCP サーバーの `apply_recipe` ツールで使えます。

## 1. 考え方

- **座標は 0〜1 の割合**です。描画領域の左上が `[0, 0]`、右下が `[1, 1]`、中心が `[0.5, 0.5]` です。
  グリッドの種類や密度に関係なく同じ座標を使えます。
- マスは「重心が図形の内側にあるか」で塗るかどうかが決まります。範囲が小さすぎると 1 マスも塗られないことがあります。
- 塗る操作（point / line / rect / ellipse / circle / bucket / text）は、**文書の対称モードに従います**。
  左右対称の図なら、`"symmetry": "horizontal"` を設定して左半分だけを描けば右半分も塗られます。
- 後の操作ほど上書きします。背景 → 大きな形 → 細部 → 消して整える、の順に書くと組み立てやすくなります。
- 色は `#rrggbb`（`#rgb` も可）です。
- 結果は必ず確かめてください。MCP では `render_preview`（画像）か `describe`（文字の図）を使います。
  CLI では `--png` で画像を書き出すか、標準出力の文字の図を見ます。

## 2. レシピの形

```json
{
  "grid": {"type": "square", "density": 12},
  "symmetry": "horizontal",
  "background": "white",
  "color": "#0f766e",
  "ops": [
    {"op": "circle", "center": [0.5, 0.5], "radius": 0.4},
    {"op": "circle", "center": [0.5, 0.5], "radius": 0.22, "erase": true}
  ]
}
```

`grid`、`symmetry`、`background`、`color`、`export` は省略できます（`grid` の `type` と `density` はどちらか片方だけでも構いません）。省略した項目は元の文書の設定のままになります
（新しい文書なら四角・密度 8・対称なし・透明・色 `#111827`）。`ops` の配列だけを書いた JSON も受け付けます。
`export` には `corner`（角丸・フィレット半径、0〜4.0 セル分）、`corner_style`（`round` / `chamfer`）、`corner_target`（`both` / `outer` / `inner`）、`smooth_mode`（`off` / `diagonal` / `curve`、外殻スムージング）、`smooth_scope`（`outer` / `all`）、`smooth_strength`（0〜1.0、既定 0.5）、`gap`（0〜0.4）、`trim`、`padding`（0〜0.5）、`merge_same_color`、`layer_groups` を指定できます（`ops` 内の `"op": "export"` でも可）。
`ops` は必須です。綴り間違いなどの知らない項目は無視し、そのことを警告で知らせるので、警告が出たら書き方を見直してください。

**色に名前を付ける（`palette`）**: 同じ色を何度も書く代わりに、`palette` で名前を付けて `"$名前"` で使えます。
配色だけを変えた案を作るときは `palette` だけを書き換えれば済みます。定義していない名前を使うとエラーになり、使える名前を知らせます。

```json
{
  "palette": {"main": "#1e3a8a", "accent": "#facc15"},
  "color": "$main",
  "ops": [
    {"op": "rect", "from": [0.2, 0.15], "to": [0.8, 0.85]},
    {"op": "rect", "from": [0.45, 0.3], "to": [0.55, 0.7], "color": "$accent"}
  ]
}
```

### グリッドの種類（`type`）

| 値 | 内容 | 向いている図 |
|---|---|---|
| `square` | 四角 | ピクセルアート、文字、幾何学的なロゴ |
| `diag` | 四角＋対角線（1 マスを 4 つの三角形に分割） | 斜めの線、矢印、とがった形 |
| `tri` | 三角形 | 三角・六角の幾何学模様 |
| `hex` | 六角形 | ハニカム、雪の結晶、有機的な形 |
| `polar` | 放射・同心円 | 円形のエンブレム、太陽、花 |
| `iso` | アイソメトリック | 立体的なキューブ、3D 風の図 |
| `diamond` | ダイヤモンド（45° 回転した四角） | ひし形の模様 |
| `circleinsquare` | 円 in 四角（バウハウス風） | 円と四角を組み合わせた図 |
| `brick` | レンガ積み（2:1 の長方形を段ごとに半分ずらす） | 壁・積み木風の文字、ブロック |
| `octagon` | 八角形＋小さな四角 | タイル模様、角を落とした形 |
| `trihex` | 六角形＋三角形（カゴメ格子） | 星形、和柄風の模様 |
| `sunburst` | 中心から放射状の線だけ | 光線、扇形、回転する図 |
| `nested` | 入れ子の四角＋対角線・中心線 | 額縁、矢印、四角いエンブレム |
| `overlap` | 隣の中心を通る円を四角格子に並べた重なり円 | 花びら・レンズ形の模様 |
| `flower` | フラワー・オブ・ライフ（三角格子の重なり円） | 花、神聖幾何学風のマーク |
| `rosette` | 中心の円のまわりに花びら円（密度＝花びらの数） | 花形・歯車形のエンブレム |
| `rings` | 三つの同心円の組を重ねたベン図形（密度＝輪の数） | 輪が重なるロゴ、ベン図 |

`trihex` 以降は、線や円で区切られた領域をそのままマスにするグリッドです。マスの形と大きさがそろっていないため、
`text` 操作より `point`・`bucket`・`ellipse` などで塗るほうが向いています。

密度の上限は種類ごとに異なります（1 マスを細かく割るグリッドほど低い）:
`square`・`hex`・`polar`・`brick` は 256、`diamond`・`octagon` は 192、`tri`・`iso` は 160、`diag` は 128、
`circleinsquare` は 112、`trihex`・`sunburst`・`nested` は 96、`overlap`・`flower`・`rosette` は 48、`rings` は 32。
上限を超えた値は上限に丸められます。

`density` は 3〜256（上限は種類ごと、上記）です。四角なら一辺のマス数で、1 マスの幅は `1 / density` です。
ロゴやアイコン用途なら 8〜24、イラストや画像に近い細密表現を AI で描く場合は 32〜96、
画像をそのままモザイク画のように写すなら 128〜256 を使えます（高密度ほど `text` の文字の図は粗い要約になります）。
`describe` の結果にある「代表的なセルの一辺」で、ほかのグリッドのマスの大きさの目安が分かります。

**高密度（64 を超える）で描くときの注意**

- `text` の 1 文字 = 1 マスは、行の文字数が密度と同じときだけ成り立ちます。密度 128 なら 128 文字 × 128 行が必要で、
  書くのも読むのも大変です。大きな形は `circle`・`ellipse`・`rect`・`line` で置き、`text` は `region` で
  一部だけ（顔・文字などの細部）に使ってください。
- `describe` や `inspect` の文字の図は最大 48×48 に縮めた要約です。高密度の図では 1 文字 = 1 マスにならないので、
  そのまま `text` に写しても再現できません。形の確認には `render_preview`（画像）を使ってください。
- 写真のような図は、レシピで描くより画像から取り込むほうが向いています（9 章のトレース）。
  レシピはその上に描き足す（文字やマークを重ねる・色を置き換える）用途に使えます。

### 対称モード（`symmetry`）

`none`、`horizontal`（左右）、`vertical`（上下）、`both`（上下左右）、`rotate180`、
`rotate4`、`rotate6`、`rotate8`（中心まわりの回転）、`kaleido4`、`kaleido6`（回転＋鏡映の万華鏡）

六角形・放射グリッドには `rotate6` と `kaleido6`、四角には `both` と `kaleido4` が合います。

放射グリッド（`polar`）は扇形のマスが `密度 × 2` 個並び、**12 時の方向がマスの境目**です。
境目の上に線を引くと左右どちらかのマスに寄るので、放射状の線はマスの中心を通る角度
（12 時から `180° ÷ 密度` だけずらした向き）に引くと、回転対称でもきれいにそろいます。
回転対称の回数（`rotate8` なら 8）は、マスの数（`密度 × 2`）を割り切れるものを選んでください。

### 背景（`background`）

`transparent`、`white`、`black`

## 3. 操作（`ops`）一覧

塗る操作には、共通で `"color": "#rrggbb"`（その操作だけの色）と `"erase": true`（塗る代わりに消す）を付けられます。

| op | 項目 | 内容 |
|---|---|---|
| `color` | `value` | 以降の描画色を変える |
| `point` | `at`、`size`（1〜5、既定 1） | 1 点を塗る。size はブラシの太さ |
| `line` | `points`（2 点以上） | 折れ線を塗る |
| `rect` | `from`、`to` | 2 点を対角とする矩形を塗りつぶす |
| `ellipse` | `from`、`to` | その矩形に内接する楕円を塗りつぶす |
| `circle` | `center`、`radius` | 円を塗りつぶす。radius は描画領域の一辺に対する割合（0.5 で全体） |
| `bucket` | `at` | 同じ状態（同じ色・または未塗り）でつながったマスを塗りつぶす |
| `text` | `rows`、`legend`、`region` | 文字で描いた図を塗る（4 章） |
| `replace_color` | `from`、`to` | 色を一括で置き換える |
| `clear` | — | 編集中のレイヤーの塗りを全部消す |
| `transform` | `region`、`action`、`dx`、`dy`、`copy` | 範囲内のマスを変換する（5 章） |
| `grid` | `type`、`density`、`carry`（既定 true） | グリッドを変える。carry なら今の絵を新しいグリッドに写す |
| `symmetry` | `mode` | 対称モードを変える |
| `background` | `value` | 背景を変える |
| `add_layer` | `name` | 編集中のレイヤーの上にレイヤーを追加し、そこを編集する（最大 3 枚） |
| `select_layer` | `index` | 編集するレイヤーを選ぶ（0 が一番下） |
| `layer_visible` | `index`、`visible` | レイヤーの表示を切り替える（非表示は書き出されない） |
| `export` | `corner`、`corner_style`、`corner_target`、`smooth_mode`、`smooth_scope`、`smooth_strength`、`gap`、`trim`、`padding`、`merge_same_color`、`layer_groups` | 書き出し・外殻スムージング・角丸・面取り設定を変える |
| `add_guide` | `kind`（`circle` / `rect` / `line` / `polygon`）、座標、`symmetry` | 任意の作図ガイド図形を追加し、交差領域を塗れるセルにする |
| `clear_guides` | — | 作図ガイドをすべて削除する |
| `guides_only` | `value`（true / false） | true でベースグリッドを使わず作図ガイドだけで分割する（Logo Grid モード） |

作図ガイド（トップレベルの `"guides": [...]` または `ops` の `"op": "add_guide"`）の書き方例（座標は 0〜1）:
- 円: `{"kind": "circle", "center": [0.4, 0.5], "radius": 0.28}`
- 長方形: `{"kind": "rect", "from": [0.2, 0.2], "to": [0.8, 0.8]}`
- 線分／直線: `{"kind": "line", "from": [0, 0.5], "to": [1, 0.5], "infinite": true}`
- 正多角形: `{"kind": "polygon", "center": [0.5, 0.5], "radius": 0.35, "sides": 6, "angle_deg": 0}`

## 4. 文字で描く（`text`）

```json
{"op": "text",
 "legend": {"#": "#1e293b", "o": "#f59e0b", "x": "erase"},
 "rows": [
   "..####..",
   ".#oooo#.",
   "#oo##oo#",
   "#oooooo#",
   ".#oooo#.",
   "..####.."
 ]}
```

- `region`（`[x0, y0, x1, y1]`、既定 `[0, 0, 1, 1]`）を `rows` の行数 × 最長の行の文字数に等分し、
  各文字の区画の中心にあるマスを塗ります。
- `.`、半角スペース、全角スペースは「何もしない」です。`legend` の値を `"erase"` にした文字は消去します。
- `legend` にない文字は現在の色で塗り、警告を出します。
- **四角グリッドで、密度と文字数を同じにすると 1 文字 = 1 マス**になります（例: 密度 8 なら 8 文字 × 8 行）。
  `region` を使う場合も、四角グリッドでは区切りを `1 / 密度` の倍数にそろえると 1 文字 = 1 マスになります
  （例: 密度 10 で `[0.3, 0.3, 0.7, 0.6]` に 4 文字 × 3 行）。区切りがマスの境目に重なると、
  左右どちらかのマスに寄って形が崩れることがあります。
  ほかのグリッドでは近いマスに割り当てられる近似になります。細かい形は四角グリッドで作り、
  `grid` 操作で別のグリッドに写すこともできます。

## 5. 変換（`transform`）

`region`（`[x0, y0, x1, y1]`）に重心が入るマスを対象に、次の `action` を行います。

- `flip_h`、`flip_v`: 左右・上下に反転
- `rotate_cw`、`rotate_ccw`: 90° 回転
- `move`: `dx`、`dy`（0〜1 の割合）だけ移動。マスの幅の整数倍にすると形が崩れません

`"copy": true` にすると元の塗りを残します（複製）。

## 6. 作例

### 左右対称の盾のマーク（四角 12）

```json
{
  "grid": {"type": "square", "density": 12},
  "symmetry": "horizontal",
  "color": "#1e3a8a",
  "ops": [
    {"op": "rect", "from": [0.17, 0.08], "to": [0.5, 0.6]},
    {"op": "ellipse", "from": [0.17, 0.3], "to": [0.83, 0.92]},
    {"op": "rect", "from": [0.42, 0.25], "to": [0.5, 0.75], "color": "#facc15"},
    {"op": "rect", "from": [0.25, 0.4], "to": [0.5, 0.5], "color": "#facc15"}
  ]
}
```

### 雪の結晶（六角形・万華鏡）

```json
{
  "grid": {"type": "hex", "density": 16},
  "symmetry": "kaleido6",
  "color": "#38bdf8",
  "ops": [
    {"op": "line", "points": [[0.5, 0.5], [0.5, 0.08]]},
    {"op": "line", "points": [[0.5, 0.3], [0.6, 0.2]]},
    {"op": "circle", "center": [0.5, 0.5], "radius": 0.06, "color": "#0ea5e9"}
  ]
}
```

### 太陽のエンブレム（放射）

```json
{
  "grid": {"type": "polar", "density": 12},
  "symmetry": "rotate8",
  "background": "black",
  "ops": [
    {"op": "circle", "center": [0.5, 0.5], "radius": 0.2, "color": "#f97316"},
    {"op": "line", "points": [[0.534, 0.242], [0.56, 0.044]], "color": "#fbbf24"}
  ]
}
```

## 7. 進め方のコツ

1. 図の目的から、グリッドの種類・密度・対称モードを先に決めます（細かい図ほど密度を上げる）。
2. 大きな形を `circle` / `rect` / `ellipse` で置き、`erase` で削って形を整えます。
3. プレビューを見て、ずれた部分を `point` や `text` で直します。
4. 2〜3 色に抑えるとロゴとして使いやすくなります。
5. 仕上がったら保存ファイルとして書き出し、人が Grid-Mon アプリで開いて微調整できるようにします。

## 8. 使い方

### コマンドライン

```sh
grid-mon-cli apply recipe.json -o logo.json --png logo.png   # レシピから作る
grid-mon-cli apply more.json --base logo.json -o logo.json    # 既存のファイルに描き足す
grid-mon-cli inspect logo.json                                # 要約と文字の図
grid-mon-cli render logo.json --svg logo.svg --trim --smooth diagonal --corner 0.35 --corner-style round  # 外殻スムージング・フィレット付き書き出し
grid-mon-cli render logo.json --png logo.png --size 2048 --smooth curve --smooth-scope outer --smooth-strength 0.6  # 曲線スムージング書き出し
grid-mon-cli render logo.json --png logo.png --size 2048 --gap 0.08 --layer-groups      # 隙間・サイズ指定
grid-mon-cli render logo.json --favicon-dir dist_icons        # favicon.ico + 各サイズ PNG 一式
grid-mon-cli render logo.json --kit-dir brand --size 1024     # バリエーション一式（カラー・白地・単色の黒・単色の白・黒地に白）
grid-mon-cli trace art.webp --type square --density 128 -o art.json --png out.png  # 画像をトレース（PNG/JPEG/WebP/BMP）
grid-mon-cli guide                                            # このガイド
```

`apply` に `--strict` を付けると、警告（読めない色・範囲外の座標など）があれば終了コード 2 で終わります。
`apply` と `inspect` の `--text-size N` で文字の図の大きさ（4〜96、0 で表示しない）を変えられます。
書き出しオプション（`--corner` / `--corner-style` / `--corner-target` / `--smooth` / `--smooth-scope` / `--smooth-strength` / `--gap` / `--trim` / `--padding` / `--no-merge` / `--layer-groups`）は、省略時は文書内の `export` 設定を引き継ぎ、指定した項目だけ上書きします。
文書側の設定を打ち消すには `--no-trim` / `--merge` を使います。PNG の `--size` は 16〜8192 です（範囲外は丸めます）。

### MCP サーバー

`grid-mon-cli mcp` を MCP クライアントに登録すると、次のツールを使えます。

`get_guide`、`new_document`、`open_document`、`apply_recipe`、`compare_recipes`、`trace_image`、`render_preview`、
`describe`、`undo`、`redo`、`save_document`、`export`

サーバーは「作業中の文書」を 1 つ持ちます。`apply_recipe` は差分として描き足すので、
少しずつ適用して `render_preview`（`smooth_mode` / `smooth_scope` / `smooth_strength` / `corner` / `corner_style` / `corner_target` / `gap` / `trim` 等も指定可）で確かめながら進められます。
`compare_recipes` は、複数の案（`variants` にレシピを 1〜6 個）を作業中の文書にそれぞれ試しに適用し、
番号付きの比較画像 1 枚と各案の要約を返します。作業中の文書は変えないので、ユーザーに案を選んでもらい、
選ばれた案を `apply_recipe` で適用してください。
`export` では `format` に `svg` / `png` / `favicon`・`kit`（どちらもディレクトリ出力）を指定できます。
`kit` はカラー・白地・単色の黒・単色の白・黒地に白のバリエーション一式です。単色版では明るい側の色を抜いて絵柄を残します。
画像の `size` は `render_preview` が 16〜2048、`export` が 16〜8192、`compare_recipes` が 64〜512 です。
範囲外の数値は丸めて続け、そのことを「警告:」として返答の先頭で知らせます。
「許可されたディレクトリ外のパス」というエラーは、ユーザーが読み書きできるフォルダーを制限しているという意味です。
別の場所で試さず、使ってよいフォルダーをユーザーに確かめてください（相対パスはそのフォルダーが基準になります）。

## 9. 画像からトレースする（`trace_image` / `grid-mon-cli trace`）

画像（PNG / JPEG / WebP / BMP。画像生成 AI の絵など）を、今のグリッドのマスの色に落とし込みます。
各マスの範囲から Oklab 知覚色空間で代表色を選び、指定した色数に減色して塗ります。画像は縦横比を保ってキャンバスの中央に合わせます。

| MCP の引数 | CLI のオプション | 内容 |
|---|---|---|
| `path` / `data` | 画像のパス（位置引数） | 画像ファイルのパス、または Base64（`data:image/png;base64,...` も可） |
| `grid_type`、`density` | `--type`、`--density` | トレースする前にグリッドを変える（省略時は今のまま） |
| `colors` | `--colors` | 減色後の色数（既定 6、0 で減色しない） |
| `palette` | `--palette "#111827,#f59e0b"` | 指定した色だけに合わせる（`colors` より優先） |
| `ignore_white` | `--keep-white`（で塗る） | 白に近い背景を塗らない（既定で塗らない） |
| `new_layer` | `--new-layer` | 新しいレイヤーを足してそこへトレースする |

- 編集中のレイヤーの塗りは置き換わります。今の絵を残したいときは `new_layer` を使います。
- 密度の目安: 画像に近づけるなら 128〜256（`square`・`hex`・`polar`・`brick` が 256 まで）、ロゴ・アイコン風なら 24〜64。
- 色数の目安: ロゴ・ポスター風なら 3〜8、写真に近づけるなら 16〜32、または 0。
- 読み込める画像は 64 MiB まで、一辺 16384 px までです。
- 元の画像は、正方形・はっきりした色・単純な背景（白や透明）ほどきれいに落とし込めます。
  画像生成 AI には「フラットな配色、白背景、中央に大きく」などと頼むと向いた絵になります。
- トレースの後は `render_preview` で確かめ、`apply_recipe` で文字やマークを重ねたり、`replace_color` で色を整えたりできます。
