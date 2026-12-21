<p align="center">
  <img src="assets/icon.svg" alt="Branchwork icon" width="96" height="96">
</p>

<h1 align="center">Branchwork</h1>

<p align="center">
  A fast, keyboard-first mind mapping and outlining app for Linux and Windows, built in Rust.<br>
  Your maps are plain Markdown files that stay readable anywhere.
</p>

---

## Overview

Branchwork lets you think visually on a mind-map canvas or linearly in an editable outline—both views stay in sync over the same document. By default, every map is just a standalone `.md` file you can open, edit, version-control, or share like any other text file. When you want to connect a collection of maps together, you can optionally open a folder (or an existing Obsidian vault) for sidebar browsing, quick switching, and `[[wikilinks]]`.

### Who it's for

- **Thinkers & planners** who want a snappy native desktop app instead of a heavy browser-based tool.
- **Markdown / Obsidian users** who want visual mind maps stored directly inside plain `.md` files without lock-in.
- **AI-assisted workflows** where an agent reads and updates the open map live over MCP while you stay in control with normal undo/redo.

## Features

### Mapping & Outlining
- **Two synchronized views**: switch between Map (`Ctrl+1`), side-by-side Split (`Ctrl+2`), and Outline (`Ctrl+3`) at any time.
- **Multiple layouts**: Mind Map, Logic Chart, Tree, Timeline (down), and Timeline (across).
- **Direct editing**: click a selected topic again, press `F2`, or just start typing to edit inside the bubble—text wraps and resizes as you type.
- **Keyboard-first & mouse-friendly**: navigate with arrows, add topics with `Tab` / `Enter`, drag topics to reorganize, box-select or `Ctrl`/`Shift`+click for multi-topic edits, fold branches from hover knobs, and pan/zoom smoothly (including touchpad pinch-to-zoom on Wayland).
- **Browser-style tabs & sheets**: keep multiple maps open along the bottom tab bar (`Ctrl+T`, `Ctrl+W`, `Ctrl+Shift+T`, `Ctrl+Tab`), and organize multi-sheet documents from the sheet switcher.

### Rich Text, Notes & Links
- **Inline formatting**: bold (`Ctrl+B`), italic (`Ctrl+I`), underline (`Ctrl+U`), strikethrough (`Ctrl+Shift+X`), inline code (`` Ctrl+` ``), highlight (`Ctrl+Shift+H`), font size, and alignment—usable on titles, notes, and selected topics.
- **Automatic word wrap**: long titles wrap cleanly inside bubbles, with optional per-topic wrap width in the Details panel.
- **Clickable links**: `[[wikilinks]]`, `[[Target|Alias]]`, and `[label](url)` links render **bold and underlined** across the canvas, outline, Details panel, and SVG/PDF exports. Backlinks are tracked across your open vault.

### Optional Vaults
- **Vaultless by default**: create, open, and save standalone `.md` maps anywhere with zero setup.
- **Folder & Obsidian vault support**: open any directory (`Ctrl+Shift+O`) to get a collapsible file sidebar (`Ctrl+Shift+B`), Quick Switcher (`Ctrl+P`), and link picker (`Ctrl+L`).

### Themes & Customization
- **Customizable interface**: toggle panels and top-bar controls from the View menu; resize the Vault, Outline, and Details panels so the map stays visible in the center.
- **3-mode app theme**: `System`, `Light`, and `Dark`. On **Omarchy**, `System` automatically follows your live desktop palette, window rounding, and app icon (`branchwork sync-icon`).
- **7 built-in map themes**: System (Omarchy), Matte, Paper, Midnight, Meadow, Ember, and Slate.
- **Per-topic styling**: 9 bubble shapes (rounded, rectangle, capsule, ellipse, diamond, hexagon, double outline, underline, text only), fill/border/text colours, line styles, and inherited branch line colours.

## How It Works

Branchwork uses **Markdown (`.md`)** as its native file format:

1. **Plain Markdown stays plain**: documents without extra styling save cleanly as standard headings, lists, and notes.
2. **Metadata stays invisible**: when you use layouts, themes, custom colours, labels, folded branches, or multiple sheets, Branchwork stores that metadata inside unobtrusive HTML comments that remain hidden in normal Markdown viewers and round-trip intact.
3. **One document, multiple views**: the canvas renderer, outline view, and SVG/PNG/PDF exporters all share the same layout and scene pipeline in `bw-core`.

Pasting text turns indented lines into topics automatically, and pasting Markdown with `#` headings imports it with nested structure and notes.

## Supported Formats

| Format | Open / Import | Save / Export | Notes |
|---|:---:|:---:|---|
| Markdown (`.md`) | Yes | Yes | Default native format; plain files open and save in place |
| SVG, PNG, PDF | — | Yes | Vector and raster exports with rich text and clickable links |
| OPML (`.opml`) | Yes | Yes | Standard outline interchange |
| FreeMind / Freeplane (`.mm`) | Yes | Yes | Classic mind-map interchange |
| Indented text (`.txt`) | Yes | Yes | One topic per line, indentation for nesting |
| XMind (`.xmind`) | Yes | Yes | Supports reading and writing `.xmind` files (titles, notes, labels, folding, layout, basic colours) |
| Legacy `.bwmap` | Yes | — | Older Branchwork format |

## Keyboard Shortcuts

| Context | Shortcut | Action |
|---|---|---|
| **Topics (Map)** | `Tab` / `Shift+Tab` | Add subtopic / add parent |
| | `Enter` / `Insert` | Add sibling / add subtopic |
| | `F2` or start typing | Edit topic inline |
| | `Delete` / `Backspace` | Delete selected topic(s) |
| | `Space` | Fold / unfold branch |
| | `Arrows` | Move between topics |
| | `Alt+Up` / `Alt+Down` | Reorder among siblings |
| **Topics (Outline)** | `Tab` / `Shift+Tab` | Indent / outdent |
| | `Up` / `Down` | Move through rows |
| | `Left` / `Right` | Collapse / expand |
| **Formatting** | `Ctrl+B` / `Ctrl+I` / `Ctrl+U` | Bold / Italic / Underline |
| | `Ctrl+Shift+X` | Strikethrough |
| | `` Ctrl+` `` / `Ctrl+Shift+H` | Inline code / Highlight |
| **Views & Navigation** | `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Map / Split / Outline view |
| | `Ctrl+0` / `Ctrl++` / `Ctrl+-` | Fit map / Zoom in / Zoom out |
| | `Ctrl+Enter` | Follow link on selected topic |
| | `Alt+Left` / `Alt+Right` | Navigate history back / forward |
| **Tabs & Files** | `Ctrl+T` / `Ctrl+N` / `Ctrl+W` | New tab / Close tab |
| | `Ctrl+Shift+T` | Reopen closed tab |
| | `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| | `Ctrl+O` / `Ctrl+S` / `Ctrl+Shift+S` | Open / Save / Save As |
| | `Ctrl+Z` / `Ctrl+Shift+Z` (`Ctrl+Y`) | Undo / Redo |
| **Vaults & Links** | `Ctrl+Shift+O` | Open folder / vault |
| | `Ctrl+Shift+B` | Toggle vault sidebar |
| | `Ctrl+P` | Quick Switcher |
| | `Ctrl+L` | Toggle link picker |

## Building & Running

### Prerequisites

- **Rust** toolchain (`cargo`, stable)
- **Windows**: Visual Studio C++ Build Tools
- **Linux (Fedora)**:
  ```sh
  sudo dnf install gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel libX11-devel \
    libXcursor-devel libXrandr-devel libXi-devel mesa-libGL-devel gtk3-devel fontconfig-devel
  ```
- **Linux (Debian/Ubuntu)**: install the matching `-dev` packages.

### Build & Test

```sh
cargo test                         # run all unit & export tests
cargo run -p branchwork            # run in debug mode
cargo build --release -p branchwork
```

The release binary is written to `target/release/branchwork` (`branchwork.exe` on Windows). Pass any file path to open it directly:

```sh
./target/release/branchwork notes.md
```

### App Icon

The default icon is defined in `assets/icon.svg` (Matte Black palette). After editing it, regenerate the bundled assets:

```sh
cargo run -p bw-core --example make_icon
```

On Omarchy, `branchwork sync-icon` renders the icon using your active desktop theme into `~/.local/share/icons/hicolor/` and refreshes the icon cache.

## Connecting an AI Agent (MCP)

Branchwork includes a built-in [Model Context Protocol](https://modelcontextprotocol.io) server so an AI agent (Claude Code, Claude Desktop, or any MCP client) can read and edit your open map live. Changes appear immediately on screen, and every edit is a normal undo step (`Ctrl+Z`).

**Claude Code:**

```sh
claude mcp add branchwork -- /path/to/branchwork mcp
```

**Claude Desktop / other MCP clients:**

```json
{
  "mcpServers": {
    "branchwork": {
      "command": "/path/to/branchwork",
      "args": ["mcp"]
    }
  }
}
```

If Branchwork is not running when an agent calls a tool, it launches automatically. Closing the agent leaves your window open.

| Read | Edit (atomic, one undo step each) | App |
|---|---|---|
| `get_document` — sheets, selection, file, unsaved state | `add_topics` — nested topics with notes, labels, style | `select_topics` |
| `get_map` — topic tree with IDs | `update_topics` — title, notes, labels, fold, style | `save` (`.md` / `.xmind`) |
| `find_topics` — search titles, notes, labels | `move_topics`, `delete_topics` | `export` (any export format) |
| `render_preview` — PNG of a sheet | `import_outline` — Markdown or indented text | `open_file`, `new_map` |
| | `update_sheet`, `add_sheet`, `delete_sheet`, `show_sheet`, `undo`, `redo` | |

`open_file` and `new_map` refuse to overwrite unsaved changes unless `discard_unsaved: true` is passed.

**Security**: the desktop app listens only on `127.0.0.1` with a random port and random token stored in `$XDG_RUNTIME_DIR/branchwork/mcp-endpoint.json` (Linux, user-readable only) or `%APPDATA%\Branchwork\mcp-endpoint.json` (Windows).

## Project Structure

```text
crates/core   bw-core — document model, undo/redo, layout, themes, scene, formats, SVG/PNG/PDF
crates/app    branchwork — egui desktop app (canvas, outline, inspector, vault panel, tabs, MCP)
assets/       app icon sources and generated icon files
```

## License

[MIT](Cargo.toml)
