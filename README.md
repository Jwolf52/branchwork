# Branchwork

An original mind-mapping app for Windows and Linux, written in Rust (egui).
It opens and saves `.xmind` files, so existing maps keep working.

## Features

- **Vaultless by default**: create, open, and save standalone `.md` maps anywhere like a word processor — no vault setup required. Vaults are an optional feature (File ▸ Vault or `Ctrl+Shift+O` to open a folder or discovered Obsidian vault, `Ctrl+Shift+B` to toggle the vault sidebar, `Ctrl+P` for Quick Switcher).
- **Browser-style map tabs**: open multiple maps at once in separate rounded tabs along the bottom bar. Supports `Ctrl+T` / `Ctrl+N` (new tab), `Ctrl+W` or middle-click (close tab), `Ctrl+Shift+T` (reopen closed tab), `Ctrl+Tab` / `Ctrl+Shift+Tab` (next / previous tab), and right-click tab menus. Multi-sheet documents are managed from the compact sheet switcher on the right side of the tab bar and in the Details panel.
- **Word-processor formatting & word wrap**: format topic titles, notes, and selected topics with bold (`Ctrl+B`), italic (`Ctrl+I`), underline (`Ctrl+U`), strikethrough (`Ctrl+Shift+X`), inline code (`` Ctrl+` ``), highlight (`Ctrl+Shift+H`), font size (`A−` / `A+`), and alignment (Left / Center / Right) via the toolbar, Format menu, or Details panel. Long titles wrap automatically inside bubbles to prevent clipping and overly wide nodes; per-topic wrap width can be tuned in Details ▸ Text.
- **Obsidian-style `[[wikilinks]]`**: inline `[[Target]]`, `[[Target|Alias]]`, and `[label](url)` links render **bold and underlined** across the canvas, outline view, inspector link chips, and SVG/PDF exports.
- **Interface & theme**: 3-mode theme picker (`System`, `Light`, `Dark`) in the top menu bar and View ▸ Theme. On Omarchy, `System` follows the live Omarchy palette automatically; all themes use friendly rounded corners and wrap cleanly in narrow/half-window layouts. The right-hand Details panel folds away with `»` and comes back with `«`.
- **Map editing**: keyboard-first (Tab, Enter, F2, Delete, arrows), drag a topic onto another to move it, undo/redo, zoom/pan (touchpad pinch-to-zoom included, also on Wayland), several sheets per file.
- **Edit in the bubble**: click a selected topic again (or press F2, or just type) and the text is edited right inside its bubble, which wraps and grows as you type.
- **Select several topics**: drag a box on empty space, or Ctrl/Shift+click. Style changes, Delete, fold and drag-to-move then apply to all of them (one undo step). Ctrl+A selects all.
- **Fold knobs**: hover a topic to see a small knob where its branches meet; click it to fold or unfold that branch. A folded branch shows a count you can click to open it again.
- **Panning**: right- or middle-drag, scroll, or drag the central topic.
- **Outline view**: the same tree as an editable indented list (`Ctrl+3`), or side by side with the map (`Ctrl+2`), rendering inline formatting and bold+underlined `[[wikilinks]]`.
- **Layouts**: mind map, logic chart, tree, timeline (down: a spine with main topics alternating left and right) and timeline (across: main topics in a row, subtopics alternating above and below).
- **Styling**: 7 built-in map themes (System (Omarchy), Matte, Paper, Midnight, Meadow, Ember, Slate); per-topic bubble shape (rounded, rectangle, capsule, ellipse, diamond, hexagon, double outline, underline, text only), fill, border, text colour, size, bold/italic/underline/strikethrough, alignment, wrap width, and line style.
- **Branch line colours**: a topic's line colour colours the line into it and every line below it; set it on the central topic to recolour the whole map. Format ▸ Line colour has quick swatches; the Details panel has a full picker.
- **Format menu and Details panel**: Layout, Map theme, Line style, Text, Bubble shape and Line colour are submenus; the panel's Topic (with a Notes formatting bar), Bubble, Text, Branch lines, Sheet and Backlinks sections fold open and shut.
- **Native Markdown format**: `.md` is the standard, default format. Plain Markdown files open and save directly in place; any extra map metadata (layout, theme, styles, labels, folding, multiple sheets) is stored inside unobtrusive HTML comments that stay invisible in Markdown viewers and round-trip cleanly.
- **Import**: `.xmind` (new `content.json` and legacy `content.xml`), OPML, FreeMind/Freeplane `.mm`, indented text, legacy `.bwmap`. Pasting text also turns lines into topics; pasted Markdown (with `#` headings) is read like an opened `.md` file, and pasting a whole map into an empty map replaces the central topic.
- **Export**: PNG, SVG, PDF, OPML, FreeMind, indented text, `.xmind`.
- **Agent connection (MCP)**: an AI agent can read and edit the open map live, see [Connecting an agent](#connecting-an-agent-mcp).

## Building

```sh
cargo test -p bw-core              # model, layout, formats, exports
cargo run -p branchwork            # debug run
cargo build --release -p branchwork
```

The release binary is `target/release/branchwork(.exe)`. Pass a file path to open it: `branchwork map.xmind`.

Windows needs the Visual Studio C++ Build Tools. Linux (Fedora) needs:

```sh
sudo dnf install gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel libX11-devel \
  libXcursor-devel libXrandr-devel libXi-devel mesa-libGL-devel gtk3-devel fontconfig-devel
```

(On Debian/Ubuntu, use the matching `-dev` packages.)

The app icon is drawn in `assets/icon.svg`. After changing it, run
`cargo run -p bw-core --example make_icon` to regenerate `icon.ico` (built into the Windows exe),
`icon-128.rgba` (window and taskbar icon) and `icon-256.png` (for a Linux `.desktop` file;
the window's app id is `branchwork`).

## Connecting an agent (MCP)

Branchwork includes an [MCP](https://modelcontextprotocol.io) server, so an AI agent (Claude Code, Claude Desktop or any MCP client) can work on the map open in the window. Changes appear on screen as they happen, and each one is a normal undo step (Ctrl+Z).

Register the command `branchwork mcp` with your client. For Claude Code:

```sh
claude mcp add branchwork -- /path/to/branchwork mcp
```

For Claude Desktop or other clients, add it to the client's MCP config:

```json
{ "mcpServers": { "branchwork": { "command": "/path/to/branchwork", "args": ["mcp"] } } }
```

If Branchwork isn't running when the agent first uses a tool, it is started. Closing the agent leaves the window open.

**Tools**

| Read | Edit (each call is one undo step, all or nothing) | App |
|---|---|---|
| `get_document`: sheets, selection, file, unsaved changes | `add_topics`: nested topics with notes, labels and style | `select_topics` |
| `get_map`: topic tree with ids | `update_topics`: title, notes, labels, fold, style | `save` (.md / .xmind) |
| `find_topics`: search titles, notes, labels | `move_topics`, `delete_topics` | `export` (any export format) |
| `render_preview`: PNG of a sheet | `import_outline`: Markdown or indented text | `open_file`, `new_map` |
| | `update_sheet` (layout, theme, line style), `add_sheet`, `delete_sheet`, `show_sheet`, `undo`, `redo` | |

`open_file` and `new_map` refuse while there are unsaved changes unless the agent passes `discard_unsaved: true`.

**How it connects**: the app listens on `127.0.0.1` on a random port and writes the port and a random token to `$XDG_RUNTIME_DIR/branchwork/mcp-endpoint.json` (Linux; readable only by you) or `%APPDATA%\Branchwork\mcp-endpoint.json` (Windows). `branchwork mcp` reads that file to connect, so only your own user account can drive the app. If several windows are open, the most recently started one is used. The code is in `crates/core/src/automation.rs` (the tools) and `crates/app/src/mcp.rs` (server and bridge).

## XMind files

- Branchwork reads titles, notes, labels, folding, layout and basic text/fill/line colours.
- It does **not** keep relationships, images, icons/markers, summaries, boundaries or free topic positions.
- When you open an `.xmind` file that XMind made, Branchwork treats it as an import: Save asks for a new file, so the original is never overwritten.
- `.xmind` files saved by Branchwork are saved in place.
- To check your own files without changing them, run this. It reports counts only, plus anything that would not be kept:

```sh
cargo run --release -p bw-core --example check_xmind -- path/to/*.xmind
```

The `.xmind` support is built only from the file format: no XMind code, assets or designs are used.

## Layout

```
crates/core   bw-core: model, undo/redo, layout, themes, scene, file formats, SVG/PNG/PDF
crates/app    branchwork: the egui desktop app (canvas, outline, inspector, menus)
```
