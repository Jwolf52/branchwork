# Branchwork

An original mind-mapping app for Windows and Linux, written in Rust (egui).
It opens and saves `.xmind` files, so existing maps keep working.

## Features

- **Map editing**: keyboard-first (Tab, Enter, F2, Delete, arrows), drag a topic onto another to move it, undo/redo, zoom/pan, several sheets per file.
- **Edit in the bubble**: click a selected topic again (or press F2, or just type) and the text is edited right inside its bubble, which grows as you type.
- **Select several topics**: drag a box on empty space, or Ctrl/Shift+click. Style changes, Delete, fold and drag-to-move then apply to all of them (one undo step). Ctrl+A selects all.
- **Fold knobs**: hover a topic to see a small knob where its branches meet; click it to fold or unfold that branch. A folded branch shows a count you can click to open it again.
- **Panning**: right- or middle-drag, scroll, or drag the central topic.
- **Interface**: light or dark menus and panels (toolbar button, or View ▸ Interface, which can also follow the system). The right-hand details panel folds away with » and comes back with «. Both choices are remembered.
- **Outline view**: the same tree as an editable indented list (Ctrl+3), or side by side with the map (Ctrl+2).
- **Layouts**: mind map, logic chart, tree, timeline (down: a spine with main topics alternating left and right) and timeline (across: main topics in a row, subtopics alternating above and below).
- **Styling**: 5 built-in themes (Paper, Midnight, Meadow, Ember, Slate); per-topic bubble shape (rounded, rectangle, capsule, ellipse, diamond, hexagon, double outline, underline, text only), fill, border, text colour, size, bold/italic and line style.
- **Branch line colours**: a topic's line colour colours the line into it and every line below it; set it on the central topic to recolour the whole map. Format ▸ Line colour has quick swatches; the Details panel has a full picker.
- **Format menu and Details panel**: Layout, Theme, Line style, Bubble shape and Line colour are submenus; the panel's Topic, Bubble, Text, Branch lines and Sheet sections fold open and shut.
- **Import**: `.xmind` (new `content.json` and legacy `content.xml`), Markdown, OPML, FreeMind/Freeplane `.mm`, indented text. Pasting text also turns lines into topics.
- **Export**: PNG, SVG, PDF, Markdown, OPML, FreeMind, indented text, `.xmind`.
- **Own format**: `.bwmap` (JSON) keeps everything: all sheets, themes, styles and notes.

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
