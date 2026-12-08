# Folio

A desktop PDF reader for Windows, written in Rust. It is also a practice project
for **software architecture**: domain-partitioned modules with simple layers inside.

Design: [docs/design-spec.md](docs/design-spec.md)

## Run it

1. Install Rust (`rustup`), then build:
   ```powershell
   cargo run -p folio
   ```
2. Folio renders pages with **PDFium**, which is a DLL, not a Rust crate. Download a
   prebuilt `pdfium.dll` for Windows x64 from
   [bblanchon/pdfium-binaries](https://github.com/bblanchon/pdfium-binaries/releases)
   (`pdfium-win-x64.tgz`, the DLL is in `bin/`) and copy it next to the executable:
   `target\debug\pdfium.dll` (and `target\release\` for release builds).
   Without it, the app opens, but opening a PDF shows "PDFium library not found".

Tests (no PDFium needed, they use in-memory fakes):

```powershell
cargo test
```

## Architecture

```
folio/
├── Cargo.toml              workspace
├── docs/design-spec.md
└── crates/
    ├── app/                executable: composition root + window shell (tabs)
    ├── shared/             shared kernel: DocumentId, PageIndex, DocumentBytes
    ├── ui-kit/             technical: design tokens (Light/Sepia/Dark) + widgets
    ├── pdf-engine/         technical: thin PDFium wrapper, no Folio concepts
    ├── library/            domain module: open files, recent documents, Home screen
    ├── viewer/             domain module: pages, navigation, zoom, Reader screen
    ├── bookmarks/          domain module (stub)
    └── search/             domain module (stub)
```

Every domain module has the same inside:

```
src/
├── lib.rs              public facade: the only thing other crates see
├── domain/             entities and rules: pure, unit-tested, no I/O
├── application/        use cases + ports (traits the module needs)
├── infrastructure/     adapters that implement the ports (files, JSON, PDFium)
└── ui/                 egui views; report user intent, never do I/O themselves
```

### Rules

**Between crates** (Cargo enforces these):

| Crate | May depend on |
|---|---|
| `shared` | nothing (only `serde`) |
| `ui-kit`, `pdf-engine` | external libraries only |
| domain modules | `shared`, `ui-kit`; `pdf-engine` only from `infrastructure/` |
| domain modules on each other | **never**: they talk through `app` |
| `app` | everything |

**Inside a module** (discipline, the compiler can't check this):

```
ui ──► application ──► domain
            ▲
     infrastructure
```

- `domain` imports nothing from the other layers.
- `application` defines the ports and never imports `infrastructure`.
- Layers are private `mod`s; `lib.rs` re-exports the facade and a `build`/`open` factory.

### How modules talk

The app shell is the only place that knows several modules:

```rust
// crates/app/src/main.rs
let opened = self.library.open(path)?;                          // library reads + records it
let reader = folio_viewer::open(&opened.document, opened.title, opened.resume_at)?;
...
ReaderEvent::PageChanged { id, page, page_count } =>            // viewer reports
    self.library.record_progress(&id, page, page_count)         // library remembers
```

`viewer` doesn't know `library` exists, and `library` doesn't know `viewer` exists.

### Checks you can do

- Delete `crates/bookmarks`: nothing but the workspace notices.
- `cargo test -p folio-library` / `-p folio-viewer`: use cases tested with fakes.
- Try `use folio_viewer::...` inside `library`: it won't compile (not a dependency).

## Status

Working: Home (continue reading, recent grid/list, drop zone), open via dialog,
drag-and-drop, command line or Ctrl+O, tabs, continuous scroll, page box, page
thumbnails, keyboard navigation (←/→ and PgUp/PgDn turn pages, ↑/↓ scroll, Home/End), zoom menu and shortcuts (Ctrl +/−/0, Ctrl+scroll), progress pill,
Light/Sepia/Dark themes, resume at last page.

Not yet: bookmarks, search/Find, markup and highlights, notes, contents (outline),
reading mode, page layouts, print, share, default-app prompt, custom title bar,
Inter/Literata fonts.

Next exercises:
1. `bookmarks`: implement the module and wire it in `app` without touching `viewer`.
2. `search`: its own `TextSource` port, adapted from `pdf-engine` in its `infrastructure/`.
3. Move page rendering to a background thread inside `viewer` (no other crate should change).
