# Folio

A fast, native PDF reader for Windows, built in Rust with a calm, paper-like interface.

Folio has a Home library that keeps your recent documents, and a tabbed Reader with
continuous scroll, thumbnails, zoom and Light/Sepia/Dark themes. Each document reopens
at the page where you left it.

Underneath, the code is split by domain: each feature is its own crate, and Cargo
enforces the boundaries between them. See [Architecture](#architecture).

## Features

- **Library:** "Continue reading", a grid or list of recent documents, starred documents,
  collections, and watched folders. Search them with Ctrl+K.
- **Opening files:** from the file dialog (Ctrl+O), by drag and drop, or from the command line.
- **Reader:** tabs, page thumbnails, a page box, and a reading-progress pill.
- **Page layouts:** Scroll (continuous), Single (one page at a time) or Two-page (side-by-side
  spreads), from the Aa view options.
- **Reading mode:** reflows a page's text into a column you can resize with the A / A buttons
  or Ctrl + / −. It needs selectable text, so scanned pages have nothing to show.
- **Navigation:** ←/→ and PgUp/PgDn turn pages (a whole spread in Two-page), ↑/↓ scroll,
  Home/End jump to the first or last page.
- **Zoom:** a zoom menu, Ctrl + / − / 0, and Ctrl+scroll.
- **Themes:** Light, Sepia and Dark, built from one set of design tokens
  ([design spec](docs/design-spec.md)).
- **Resume:** every document reopens at the last page you read.

## Tech stack

| Concern | Choice |
|---|---|
| Language | Rust (edition 2024), Cargo workspace |
| UI | [egui](https://github.com/emilk/egui) / eframe (immediate mode) |
| PDF rendering | [PDFium](https://pdfium.googlesource.com/pdfium/) via `pdfium-render` |
| File dialogs | `rfd` |
| Persistence | JSON via `serde` / `serde_json` |
| Errors | `thiserror` |

## Architecture

Folio is a **modular monolith**. Code is grouped by business domain (library, viewer,
bookmarks, search), not by technical layer. Each domain is a crate with a small public
facade, and the layers live inside each crate.

### Why this design

- **Changes stay in one place.** A feature like "remember the last page" touches the
  `library` crate and nothing else.
- **The compiler enforces the boundaries.** A crate can only use what its `Cargo.toml`
  declares, so `viewer` can't reach into `library` even by accident.
- **The core logic is easy to test.** Domain logic is pure, and the use cases depend
  on traits (ports). The tests run against in-memory fakes, with no PDFium and no file system.
- **The PDF engine can be swapped.** PDFium is used only in infrastructure adapters.
  Replacing it means rewriting those adapters, not the app.

### Workspace

```
folio/
├── Cargo.toml              workspace
├── docs/design-spec.md     colors, type, components, screens
└── crates/
    ├── app/                executable: composition root + window shell (tabs)
    ├── shared/             shared kernel: DocumentId, PageIndex, DocumentBytes
    ├── ui-kit/             design tokens (Light/Sepia/Dark) + reusable widgets
    ├── pdf-engine/         thin PDFium wrapper, no Folio concepts
    ├── library/            domain: open files, recent documents, Home screen
    ├── viewer/             domain: pages, navigation, zoom, Reader screen
    ├── bookmarks/          domain: planned
    └── search/             domain: planned
```

### Inside a domain crate

Every domain crate has the same layout:

```
src/
├── lib.rs              public facade: the only thing other crates see
├── domain/             entities and rules: pure, unit-tested, no I/O
├── application/        use cases + ports (traits the module needs)
├── infrastructure/     adapters that implement the ports (files, JSON, PDFium)
└── ui/                 egui views: report user intent, never do I/O
```

```
ui ──► application ──► domain
            ▲
     infrastructure
```

- `domain` imports nothing from the other layers.
- `application` defines the ports and never imports `infrastructure`.
- The layers are private modules. `lib.rs` re-exports only the public API: a
  `build`/`open` factory plus the types callers need (views, actions, events, value types).

### Dependency rules

| Crate | May depend on |
|---|---|
| `shared` | nothing (only `serde`) |
| `ui-kit`, `pdf-engine` | external libraries only |
| domain crates | `shared`, `ui-kit`, `pdf-engine` |
| domain crates on each other | **never**: they talk through `app` |
| `app` | any crate it wires together |

Cargo enforces these rules between crates: a crate can't import what its `Cargo.toml`
doesn't declare. Inside a domain crate, only `infrastructure/` uses `pdf-engine`. That rule
is a convention, because Cargo can't check which module of a crate uses a dependency.

### How the domains talk

The app shell is the only code that knows several domains. It passes data between them:

```rust
// crates/app/src/main.rs (simplified: error handling omitted)
let opened = self.library.open(path)?;                          // library reads + records it
let reader = folio_viewer::open(&opened.document, opened.title, opened.resume_at)?;
...
ReaderEvent::PageChanged { id, page, page_count } =>            // viewer reports
    self.library.record_progress(&id, page, page_count)         // library remembers
```

`viewer` doesn't know that `library` exists, and `library` doesn't know about `viewer`.
A new feature plugs in the same way: a new crate, plus a few lines of wiring in `app`.

## Getting started

### Requirements

- Windows 10/11 (x64)
- Rust toolchain via [rustup](https://rustup.rs/)
- `pdfium.dll`: PDFium is a native library, not a Rust crate

### Build and run

1. Download a prebuilt PDFium for Windows x64 from
   [bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries/releases)
   (`pdfium-win-x64.tgz`; the DLL is in `bin/`).
2. Copy `pdfium.dll` next to the executable: `target\debug\` (and `target\release\`
   for release builds).
3. Run:

   ```powershell
   cargo run -p folio
   ```

Without the DLL, the app still opens, but opening a PDF shows "PDFium library not found".

### Tests

The tests use in-memory fakes, so they don't need PDFium:

```powershell
cargo test
```

## Roadmap

- **Bookmarks:** implement the `bookmarks` crate and wire it into `app` without touching `viewer`.
- **Search / Find:** give `search` its own `TextSource` port, implemented with `pdf-engine`
  in its infrastructure layer.
- **Background rendering:** render pages on a worker thread inside `viewer`, with no
  changes outside it.
- Later: highlights and notes, document outline, print, a custom
  title bar, and the Inter/Literata fonts from the design spec.
