# Grid-Mon

[日本語](README.md) | English

Grid-Mon is a fast, fully local desktop app for sketching logos, icons and emblems by filling the cells of geometric grids.
You can also make designs together with AI: chat AIs, MCP-capable AI clients and image-generation AIs.

Current version: 1.6.0 (check with `grid-mon-cli --version`)

![Grid-Mon Showcase](docs/images/hero-showcase.png)

> **Note:** The app's interface and the documents in `docs/` are in Japanese. This page gives English names for
> the menu items it mentions, with the Japanese label in brackets so you can find them in the app.
> The two AI guides in `docs/` are read by the AI itself, so they work the same whatever language you talk to it in.

## Getting started

**Requirements**: Windows 10 / 11 (64-bit). Grid-Mon is developed and tested on Windows
(the code is set up to build for macOS and Linux too, but that is untested).

### Using the release package (no build needed)

If you have the release zip (`Grid-Mon-<version>-windows-x64.zip`), extract it and use the files below. No installation is needed.

| File | What it is |
|---|---|
| `grid-mon.exe` | The app (double-click to start) |
| `grid-mon-cli.exe` | Command-line tool and MCP server (for use with AI) |
| `README.md`, `README.en.md`, `docs\` | This guide, plus the AI guides and MCP setup instructions |
| `LICENSE` | License (MIT) |
| `THIRD-PARTY-LICENSES.txt` | Licenses of the bundled third-party libraries |
| `examples\recipes\` | Example recipes |

**About the warning on first launch**: the exe files are not code-signed, so Windows SmartScreen may show
"Windows protected your PC". If you trust where the package came from, click "More info" → "Run anyway"
(it is not shown again). If you downloaded the zip, right-click it → Properties → check "Unblock" before
extracting to make the warning less likely.

Settings and autosave go to `%APPDATA%\Grid-Mon\`. To uninstall, delete the extracted folder and that folder.

You can build the release package from source with `scripts\package.ps1` (see [Build and run](#build-and-run)).

### Building from source

Install [Rust](https://www.rust-lang.org/tools/install) (a version that supports Edition 2024), then follow [Build and run](#build-and-run).

### Documents

| Document | For | Contents |
|---|---|---|
| This README | Users and developers | Features, building, using Grid-Mon with AI, shortcuts |
| [docs/mcp-setup.md](docs/mcp-setup.md) (Japanese) | People connecting an AI | How to register the MCP server in Claude Code, Claude Desktop, Cursor, VS Code, Codex CLI and Gemini CLI, and troubleshooting |
| [docs/ai-chat-prompt.md](docs/ai-chat-prompt.md) | Chat AIs | Instructions you paste into a chat so the AI replies with a recipe (JSON). Same text as the app's "Copy instructions" button |
| [docs/ai-guide.md](docs/ai-guide.md) | AIs using MCP or the CLI | Full guide to writing recipes and tracing images. Same text as MCP `get_guide` and `grid-mon-cli guide` |
| [examples/recipes/](examples/recipes/) | People and AIs | Example recipes (also in the app's template gallery) |

## Features

- **Fully local and offline**: no account, no network access, a single executable (`grid-mon.exe`).
- **Fast canvas**: Rust + egui (wgpu backend), cached triangulated meshes and a spatial index.
- **17 grid types, density 3 to 256**:
  - Tilings: square, square with diagonals, triangle, hexagon, radial/concentric, isometric (3D look), diamond (45°), circle-in-square (Bauhaus style), brick, octagon + square.
  - Circles and construction lines: trihexagonal (kagome), sunburst, nested squares, overlapping circles, Flower of Life, rosette, three rings. Every region cut out by the lines and circles becomes a cell (a general engine in `arrangement.rs`, using `i_overlay`). The maximum density is 32 to 96 depending on the type.
  - Presets for logos (3 to 24), for AI drawing and precise tracing (**32 / 48 / 64 / 96**) and for photo-like mosaics (**128 / 192 / 256**). Logarithmic slider and zoom up to 1600%.
  - Square, hexagon, radial and brick grids go up to 256; the other types are capped so a grid stays under about 70,000 cells. Fill meshes are rebuilt only when something changes, and the finished-look preview is built on a background thread once editing settles. Above density 64, the slider applies when you release it.
  - Limits at high density: changing the density pauses for 0.5 to 1 second while the grid is rebuilt and the drawing is transferred, and a file fully painted at density 256 is about 3 MB.

![17 Grid Types and Construction Guides](docs/images/grids-catalog.png)
- **Painting and editing**:
  - Click or drag to paint (fast drags are interpolated), eraser, bucket fill, eyedropper.
  - Pen and eraser sizes (1 to 5, remembered separately, shown at the cursor, and working with symmetry).
  - `Ctrl + click` with the eraser erases a connected same-colour area; with the selection tool it selects one.
  - Shape tools: line, rectangle, ellipse (live preview, symmetry support, right-drag to erase).
  - Selection tool: drag to select, then move, duplicate (`Ctrl + drag`), flip, rotate 90°, delete, or nudge one cell with the arrow keys.
  - Copy / cut / paste. Selections are stored independently of the grid, so you can paste into another density or grid type.
  - Reference image (PNG / JPEG / WebP / BMP, by file picker, drag and drop, or `Ctrl + Shift + V` from the clipboard), shown semi-transparent with adjustable scale and position, plus **one-click tracing to the grid** in the Oklab colour space (colour count, skip white background, match the current palette). The reference image is never saved or exported.
  - Layers (up to 3): add, delete, reorder, merge down, show/hide. Exports combine the visible layers.
  - 5 palette presets, **saved custom palettes**, free colours, and replace-a-colour-everywhere.
  - Colour suggestions that harmonise with the current colour (complementary, analogous, triad, lighter/darker) and a recent-colours history.
  - Colour variations (inverted, greyscale, hue-rotated, lighter/darker) side by side, applied with one click.
  - **Random ideas**: generates 9 designs from the current grid, symmetry and palette to compare and apply.
  - **Template gallery**: start from a shield, snowflake, sun, isometric cube, Bauhaus pattern, diamond star and more.
  - **Snapshots**: keep up to 12 versions of a design as thumbnails to compare and switch between.
  - 10 symmetry modes (left-right, top-bottom, both, 180° rotation, 4/6/8-fold rotation, kaleidoscope 4/6) with on-canvas guides.
  - Changing the density keeps the drawing's shape by transferring it to the new grid (no loss while dragging the slider).
  - Option to transfer the drawing (**all layers**) when switching grid types.
  - Undo / redo, including grid type, density, symmetry and background changes.
  - Zoom at the cursor (up to 1600%), panning, and a **live finished look on the main canvas** (outline smoothing, rounded corners, chamfers and gaps; toggle with the top bar or `K`), a clickable mini preview including single-colour (white/black) versions, and app-icon and lockup previews.
  - **Drag and drop** for saved files, AI recipes and reference images, and **live reload** when the file is changed outside the app (edits from the CLI or MCP come in as an undoable step; if you have unsaved edits, the app asks which to keep).
  - Undo history is capped at 100 steps and 128 MiB, so large multi-layer drawings don't use too much memory.
- **Saving and exporting**:
  - Save and open documents as JSON, recent files, and autosave and restore (Windows: `%APPDATA%\Grid-Mon\autosave.json`).
  - **SVG export that merges same-colour cells** into one `<path>` per colour (`i_overlay`), or one shape per cell, plus **copy SVG to the clipboard**.
  - PNG export at 512 / 1024 / 2048 / 4096 px, rendered directly with `tiny-skia`.
  - Copy the PNG or the document JSON to the clipboard, to paste into chats or design tools.
  - **Construction guides (Logo Grid-style intersections, `D` tool)**: place circles, rectangles, lines, segments and regular hexagons, and every region they cut becomes a paintable cell. Use them on top of the base grid or alone (Logo Grid mode), with snapping, symmetry, presets (golden-ratio circles, rule of thirds, cross + diagonals, two circles), and recipe/MCP support.
  - **Outline smoothing (pixel art to smooth vector)**: non-destructively smooth staircase edges of grid drawings with two modes — Diagonal (connects 1–2 cell steps with 45° diagonals while keeping long edges sharp) and Curve (Chaikin corner-cutting for organic silhouettes) — plus Outer-only / All scope (pins shared colour boundaries so multi-colour designs never develop gaps) and strength (10 to 100%). Composes cleanly with fillet/chamfer.
  - **Fillet and chamfer tool (`C`) with canvas display (`K`)**: round merged shapes with true circular arcs (cubic Béziers) or bevel them, up to 4 cells. Apply to all corners, outer corners only or inner corners only, or drag individual corners to set their own radius, mirrored by symmetry. These settings are saved in the document.
  - Shared SVG/PNG options: merge same-colour cells, trim to the painted area (0 to 50% margin), outline smoothing (off / diagonal / curve, outer / all scope, strength), fillet/chamfer (0 to 400%), gap between cells (0 to 40%), and one `<g>` group per layer in SVG.
  - Open a file from the command line with `grid-mon.exe <path>` (saved documents, recipes or images). The app icon is embedded.
  - SVG paths get `id="color-rrggbb"` per colour, so design tools can handle each colour separately.
  - **Favicon set export**: `favicon.ico` (16/32/48/256 px) plus 16/32/180/192/512/1024 px PNGs.
  - **Logo variation kit export**: color, color on white, black only, white only and white on black, as SVG / PNG in one go (the single-color versions knock out the lighter colors so the design stays readable). CLI: `--kit-dir`; MCP: `export` with `format: "kit"`.

![Non-destructive Finish Effects Comparison (Round Fillet, Chamfer, Outline Smoothing)](docs/images/finish-effects.png)

## Project structure

A Cargo workspace with three crates. The app and the CLI share a GUI-independent core.

- `crates/gridmark-core`: geometry, grid generation, adjacency graph, document state, SVG/PNG export (no GUI)
- `crates/gridmark-app`: the egui desktop UI (binary: `grid-mon`)
- `crates/gridmark-cli`: command-line tool and MCP server for AI and scripts (binary: `grid-mon-cli`)
- `docs/ai-guide.md`: guide to writing recipes (operation scripts), for AIs using the CLI or MCP
- `docs/ai-chat-prompt.md`: instructions to give a chat AI so it outputs recipe JSON
- `docs/mcp-setup.md`: how to register the MCP server in AI clients (for people)
- `examples/recipes/`: example recipes

## Build and run

You need a Rust toolchain that supports Edition 2024.

```powershell
# Run the tests
cargo test --workspace

# Lint (Clippy)
cargo clippy --workspace --all-targets

# Release build (creates target/release/grid-mon.exe and grid-mon-cli.exe)
cargo build --release

# Start the app
cargo run --release -p gridmark-app

# Build the release package (dist\Grid-Mon-<version>-windows-x64.zip); also runs the release build and tests
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
```

## Using Grid-Mon from AI and scripts

Pick one of three ways, depending on your AI and what you want to do.

| Method | Good for | Needs | How |
|---|---|---|---|
| Give a chat AI the instructions | ChatGPT, Claude, Gemini and other AIs in a browser that can't use MCP | The app only | [With a chat AI](#with-a-chat-ai-no-commands-needed) |
| Connect over MCP | MCP-capable AIs such as Claude Code, Claude Desktop, Cursor and VS Code. The AI can draw, check the image and fix it on its own | `grid-mon-cli.exe` | [docs/mcp-setup.md](docs/mcp-setup.md) (Japanese) and [MCP server](#mcp-server) |
| Command line | Batch processing in scripts, AI agents with a terminal | `grid-mon-cli.exe` | [Command line](#command-line-grid-mon-cli) |

Whichever you use, you can bring in pictures from an image-generation AI with [image tracing](#with-an-image-generation-ai-mosaics-and-tracing).

Designs can be built from **recipes** (JSON operation scripts). Coordinates are fractions (0 to 1) of the drawing area,
so the same recipe works with any grid type and density.
See [docs/ai-guide.md](docs/ai-guide.md) (also printed by `grid-mon-cli guide`) for how to write them.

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

### With an image-generation AI (mosaics and tracing)

You can turn a picture from an image-generation AI into a grid design.

1. Make a picture with the AI and save it as PNG / JPEG / WebP / BMP (or copy the image and press `Ctrl + Shift + V` in the app). Square images with clear colours and a simple background trace best.
2. Choose a density: 24 to 64 for a logo look, 128 to 256 for a photo-like mosaic. Square and hexagon grids go finest.
3. In the right panel, open "Reference image" (下絵) → "Load image..." (画像を読み込む...), or drag the image onto the canvas.
4. Choose the colour count (as is, or 2 to 16), whether to skip a white background and whether to match the palette, then press "Trace to grid" (グリッドへ自動トレース).
5. Touch up by hand and export. Undo reverts the trace.

Fewer colours (4 to 8) give a logo or poster look; "as is" (そのまま) stays close to the photo.
You can also hand the traced design to a chat AI or over MCP and have it add more.

The same tracing is available from the CLI (`grid-mon-cli trace`) and MCP (`trace_image`).
An AI that can both generate images and use MCP can go all the way: make a picture, trace it, check the preview and keep drawing.

### With a chat AI (no commands needed)

Even AIs that can't use MCP or commands (ChatGPT or Claude in a browser) work with just the app.

1. In the app, open File (ファイル) → "Apply AI recipe..." (AI のレシピを適用...) and press "Copy instructions" (説明書をコピー).
   The text is [docs/ai-chat-prompt.md](docs/ai-chat-prompt.md); you can also send the file itself.
2. Paste it into the chat, send it, and describe the design you want.
3. Paste the AI's whole reply into the box and press "Apply" (適用). The JSON is extracted even if the reply has other text or code fences around it.
4. To revise, press "Copy description of current design" (今の図の説明をコピー), paste it into the chat and ask for changes.

Undo reverts an applied recipe. By default the recipe starts from a blank document; untick the checkbox to draw on top of the current design.

Main operations: `point` (with size) / `line` / `rect` / `ellipse` / `circle` / `bucket` / `text` (drawing with characters) /
`replace_color` / `clear` / `transform` (flip, rotate, move) / `grid` / `symmetry` / `background` / `export` (outline smoothing, rounded corners, chamfers, gaps and more) / `add_guide` and `guides_only` (construction guides) / layer operations

### Command line (`grid-mon-cli`)

```powershell
# Build from a recipe and write a document and a PNG (the document opens in the Grid-Mon app)
grid-mon-cli apply examples/recipes/shield.json -o shield.json --png shield.png

# Draw on top of an existing document
grid-mon-cli apply more.json --base shield.json -o shield.json

# Print a summary and a text picture (lets AIs that can't see images check the result)
grid-mon-cli inspect shield.json

# Export SVG / PNG (--size sets the PNG edge, --trim crops to the painted area)
grid-mon-cli render shield.json --svg shield.svg --png shield.png --size 2048 --trim

# Trace an image onto a grid (6 colours, white background left empty; --palette sets colours, --new-layer uses a new layer)
grid-mon-cli trace art.png --type square --density 128 --colors 6 -o art.json --png art_grid.png

# Stop with exit code 2 on any warning (unreadable colour, out-of-range coordinates, ...), for automation
grid-mon-cli apply recipe.json -o out.json --strict
```

### MCP server

`grid-mon-cli mcp` starts an MCP server. MCP clients such as Claude Desktop and Claude Code can then use
`get_guide` / `new_document` / `open_document` / `apply_recipe` / `trace_image` (trace an image onto the grid) /
`compare_recipes` (shows several candidate recipes side by side in one image) / `render_preview` (returns a preview image) / `describe` / `undo` / `redo` / `save_document` / `export` (SVG / PNG / favicon set / variation kit, with outline smoothing, rounded corners, chamfers, gaps and layer groups).
How to register it in Claude Code, Claude Desktop, Cursor, VS Code, Codex CLI and Gemini CLI, how to check the connection,
and troubleshooting are in **[docs/mcp-setup.md](docs/mcp-setup.md)** (Japanese).
Start it with `grid-mon-cli mcp --workspace-root <dir>` to restrict file access to that directory.

The intended workflow: the AI draws, checks the image and fixes it until the design is right, then a person finishes the saved document in the app.

Registering with Claude Code (adjust the path to where you built or extracted it):

```powershell
claude mcp add grid-mon -- E:\path\to\Grid-Mon\target\release\grid-mon-cli.exe mcp
```

Claude Desktop config file (`claude_desktop_config.json`):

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

### Ideas (not implemented)

- **An in-app "instruct in words" box**: call the Claude API from the app to turn a written request into a recipe and apply it.
  This needs API key management and costs money per use, so it will be considered when there is a need.

## Controls and shortcuts

### Mouse
- **Left click / drag**: paint (erase with the eraser; fill a connected area with the bucket; fast drags are interpolated)
- **Right drag / `Alt + left`**: erase (with the bucket, erase a connected area)
- **`Shift + left click` / `I + left click`**: eyedropper (pick a cell's colour)
- **`Ctrl + left click`**: with the eraser, erase a connected same-colour area; with the selection tool, select one
- **Mouse wheel** (also `Ctrl + wheel` / pinch): zoom in and out around the cursor
- **Middle drag / `Space + left drag`**: pan the canvas
- **Middle double-click**: reset zoom and position

### Keyboard
- `B` / `E` / `F`: paint / eraser / bucket fill
- `L` / `U` / `O`: line / rectangle / ellipse
- `M`: selection tool
- `C`: fillet tool (drag a corner to set its radius, click to toggle round/square, `Alt + click` to toggle round/chamfer, right-click to reset a corner)
- `D`: construction guide tool (drag to place circles, rectangles, lines, segments and regular hexagons, then paint the regions they cut; right-click removes the nearest guide)
- `K`: toggle the finished look (rounded corners etc.) on the canvas
- `Ctrl + Shift + V`: paste a clipboard image as the reference image
- `H` / `V` / `T` / `Shift + T`: flip the selection left-right / top-bottom, rotate it 90° right / left
- `Delete` / `Esc` / arrow keys: delete the selection / deselect / move it one cell
- `Ctrl + A` / `Ctrl + C` / `Ctrl + X` / `Ctrl + V`: select all / copy / cut / paste in place
- `1` to `9`, `0`: pick palette colour 1 to 10
- `G`: show or hide grid lines and symmetry guides
- `S`: cycle symmetry modes
- `[` / `]`: grid density `-1` / `+1`
- `,` / `.`: pen size `-1` / `+1` (eraser size while erasing)
- `Tab`: cycle backgrounds (transparent / white / black)
- `+` / `-`: zoom in / out by a step
- `R` / `Ctrl + 0`: reset zoom and position
- `Ctrl + Z` / `Ctrl + Shift + Z` (`Ctrl + Y`): undo / redo
- `Ctrl + N` / `Ctrl + O`: new / open
- `Ctrl + S` / `Ctrl + Shift + S`: save / save as
- `Ctrl + E`: export SVG
- `Ctrl + Shift + C`: copy SVG to the clipboard
- `F1` / `?`: show the shortcut list in the app

## License

MIT License. See [LICENSE](LICENSE) for the full text (Copyright (c) 2026 hinatahugu29).

The copyright notices and licenses of the third-party libraries built into the executables (about 200; MIT, Apache-2.0, BSD, ISC, Zlib, Unicode, and the OFL and Ubuntu Font License for the bundled fonts)
are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt). Include this file when you redistribute
(`scripts\package.ps1` does this for you). After changing dependencies, regenerate it with:

```powershell
cargo install --locked cargo-about --features cli   # first time only
cargo about generate --fail about.hbs -o THIRD-PARTY-LICENSES.txt
```

## Credits and main dependencies

- [egui / eframe](https://github.com/emilk/egui) (MIT OR Apache-2.0)
- [i_overlay](https://github.com/iShape-Rust/iOverlay) (MIT OR Apache-2.0) — polygon union of same-colour cells
- [tiny-skia](https://github.com/linebender/tiny-skia) (BSD-3-Clause) — PNG rasterisation
- [rfd](https://github.com/PolyMeilex/rfd) (MIT) — native file dialogs
- [image](https://github.com/image-rs/image) (MIT OR Apache-2.0) — loading reference images (PNG / JPEG / WebP / BMP)
- [arboard](https://github.com/1Password/arboard) (MIT OR Apache-2.0) — pasting reference images from the clipboard
- [serde / serde_json](https://github.com/serde-rs/serde) (MIT OR Apache-2.0)
