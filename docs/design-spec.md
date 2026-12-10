# Folio — PC PDF reader design spec

Desktop PDF reader for **Windows**, with an **iOS-style** look (rounded cards, segmented controls, toggle switches, soft shadows) and a warm, paper-like palette. Reading feel inspired by e-reader apps; tools follow common PDF reader conventions (Adobe, Edge). "Folio" is a placeholder name.

Mockup: https://claude.ai/artifact/J7hiN4D5duCoX78UzTNNxA (screens: Home/Library, Reader)

## 1. Colors

### App chrome (Light theme, default)
| Token | Hex | Use |
|---|---|---|
| bg | `#ECEBE8` | Window background, main content area |
| sidebar | `#F4F3F0` | Sidebar background |
| titlebar | `#DCDAD5` | Windows title bar, progress tracks |
| toolbar | `rgba(246,245,242,.94)` | Translucent toolbar |
| surface | `#FFFFFF` | Cards, popovers, PDF page |
| line | `#D4D2CD` | Borders, separators |
| fill | `rgba(120,110,95,.12)` | Search field, segmented control track, input bg |
| ink | `#1C1C1E` | Main text |
| ink-2 | `#5E5E62` | Secondary text, counts, meta |
| dashed | `#C9C7C1` | Drop-zone dashed border |
| page-ink | `#1F1F21` | Text on the PDF page |

### Accent
| Token | Hex | Use |
|---|---|---|
| accent | `#0F766E` (teal) | Primary buttons, links, selected tab/thumbnail, progress fill. White text on it passes contrast |
| accent-soft | `#E1EFEC` | Selected sidebar item background |
| accent-on-soft | `#0B5D57` | Text/icon on accent-soft |
| switch-on | `#34C759` | iOS toggle "on" |
| switch-off | `rgba(120,120,128,.32)` | iOS toggle "off" |

### Reader themes
| Token | Light | Sepia | Dark |
|---|---|---|---|
| shell bg | `#ECEBE8` | `#EDE4D3` | `#1C1C1E` |
| title bar | `#DCDAD5` | `#E0D5BF` | `#111113` |
| toolbar | `rgba(246,245,242,.94)` | `rgba(243,235,220,.94)` | `rgba(36,36,38,.94)` |
| sidebar | `#F4F3F0` | `#EDE4D3` | `#1C1C1E` |
| ink | `#1C1C1E` | `#3B2F22` | `#ECEBE8` |
| ink-2 | `#5E5E62` | `#6B5A45` | `#AEAEB4` |
| line | `#D4D2CD` | `#D3C5A8` | `#38383A` |
| fill | `rgba(120,110,95,.12)` | `rgba(120,96,60,.12)` | `rgba(118,118,128,.24)` |
| card / popover | `#FFFFFF` | `#F8F1E3` | `#2C2C2E` |
| page bg | `#FFFFFF` | `#F7EFDD` | `#232325` |
| page ink | `#1F1F21` | `#3B2F22` | `#DADADF` |
| accent | `#0F766E` | `#8A4B12` | `#5FC2B6` |
| thumbnail lines | `#DCDAD5` | `#DCCDAE` | `#444448` |

### Highlights
Yellow `#FFE680` · Green `#B8EBA8` · Blue `#AFD5FF` · Pink `#FFB8D2`. In dark theme highlights use `rgba(255,214,10,.35)`.
Selection menu background: `rgba(40,40,44,.94)`, white text.

### Sample book covers (placeholders)
`#2F4A3A` green, `#6B2E2A` red, `#22384F` navy, `#D8CFC0` beige, `#1C1C1E` black with `#F2C14E` text, documents `#FFFFFF` / `#EFE9DD` / `#E6EEF0`.

## 2. Typography
- **UI font:** Inter (stand-in for Apple's SF Pro, which can't be shipped on Windows). Fallback: "Segoe UI Variable", "Segoe UI", system-ui.
- **Reading font:** Literata (serif), used on pages, covers, the "Aa" button.

| Style | Size / weight |
|---|---|
| Large title (Home) | 34px / 700, letter-spacing -0.02em |
| Section title | 20px / 700 |
| Body / sidebar items / buttons | 14px / 400–600 |
| Toolbar labels, menus | 13px |
| Secondary / meta | 12px |
| Small labels, page numbers | 11px |
| Page text | ~15.7px at Fit width (scales with zoom), line-height 1.6 |
| Chapter header on page | 0.62em, uppercase, letter-spacing .08em, 55% opacity |

## 3. Shape, spacing, depth
- Radius: buttons/inputs 8–9px · cards 12–14px · popovers 12–14px · pill buttons 20px (fully round) · segmented inner 7px · PDF page 2px.
- Spacing: page padding 20–36px · section gap 28px · card padding 14–16px · grid gap 22–26px · toolbar item gap 6px.
- Touch targets: min 36px in toolbar, 40–44px for primary controls.
- Shadows: card hover `0 10px 24px rgba(0,0,0,.16)` · page `0 2px 12px rgba(0,0,0,.14)` · popover `0 12–16px 32–40px rgba(0,0,0,.2)` · segmented selected `0 1px 3px rgba(0,0,0,.15)`.
- Icons: 18–20px stroke icons, 1.8–2px stroke, rounded.

## 4. Window (Windows conventions)
- Title bar 40px, `titlebar` color, app mark (20px Folio logo glyph, `kit::logo`) + name on the left.
- Minimize / Maximize / Close at the top right, 46×40px each.
- Reader: open documents appear as **tabs** in the title bar (active tab uses shell bg with top corners 9px), plus a "+" new tab.

## 5. Screens and components

### Home / Library
- Sidebar (≈250px): search field (Ctrl+K), Home (selected), All documents, Starred, Highlights & notes; Collections with counts; Watched folders + "Add folder…". None are watched on first run; the mockup shows Downloads and Documents after the user added them.
- "Set as default PDF app" banner (white card, accent pill button + "Not now").
- Header: large title "Home" + "Open file · Ctrl+O" pill button.
- Continue reading: 3 cards (cover, title, folder + page, progress bar 4px, meta line).
- Recent files: Grid / List segmented control, "Sort: Last opened". Grid = page-shaped thumbnails (8.5:11), title, meta. List = thumbnail, name, folder, progress, last opened.
- Drop zone: dashed 2px border, "Drop PDF files here, or right-click any PDF in File Explorer…".

### Reader
- **Toolbar** (left → right): sidebar toggle · page number box ("108 of 318", typeable) · centered zoom control (− / "Fit width ▾" / +) · Markup · Find · Aa (view options) · Print · Share.
- **Zoom menu:** Fit width, Fit page, 75%, 100% (Ctrl+0), 125%, 150%; hint "Ctrl + scroll or Ctrl +/− also zooms".
- **Sidebar** (248px), segmented: Pages (thumbnail grid, 2 columns, current page has accent ring + accent pill number) · Contents (grouped list, current chapter in accent) · Notes (cards with color bar, quote, note, "Export notes").
- **Document:** continuous vertical scroll by default; layouts Scroll / Single / Two-page.
- **Selection menu** (iOS edit-menu style, dark): 4 highlight color dots, Note, Copy, Look Up.
- **Find bar** (top right popover): field, "2 of 7", ↑ ↓, "Done".
- **View options popover:** theme cards (Light / Sepia / Dark), Page layout segmented control, Reading mode iOS switch ("Reflow text so you can resize it") with text size A / A buttons, disabled until reflow is on.
- **Markup palette** (floating, bottom center): Highlight, Underline, Note, Draw, Text, Sign; selected tool = accent fill, white text.
- **Progress pill** (floating, bottom center, 420px): page slider + "34% · 14 min left in chapter".

## 6. Key UX decisions
- Zoom, not text size, is the main control: PDFs have a fixed layout. Text size only works in Reading mode (reflow).
- Page box + thumbnails because many PDFs have no table of contents.
- Continuous scroll default, tabs for multiple documents, Ctrl shortcuts: matches Adobe/Edge habits on Windows.
- Default-app prompt, because Windows opens PDFs in Edge otherwise.
- Kept from e-readers: themes, highlight colors, notes export, time left in chapter.
