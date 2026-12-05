# Mobile layout standard

The web app is one responsive UI. Phones get **the same pages and the same features** as desktop:
nothing is hidden or dropped on small screens, only re-flowed. Follow these rules for every page and
component; the tokens and utilities live in `web/src/styles.css`.

## Target sizes

- Design and check at **390 × 844** (iPhone 14–16). It must also work at **360** (small Android) and
  **375** (iPhone SE / mini) wide, and at 1440 on desktop.
- The page never scrolls sideways: `document.documentElement.scrollWidth` equals the window width.
  `pnpm smoke:demo` fails on horizontal overflow at 390 px.

## Breakpoints

Tailwind defaults, mobile first: unprefixed classes are the phone layout.

| Prefix | From | Used for |
| --- | --- | --- |
| (none) | 0 | phone: one column, 2-up stat grids, island nav |
| `sm:` | 640 px | large phones / small tablets: desktop gutters and tile padding |
| `md:` | 768 px | top nav replaces the island; page headers go side by side |
| `lg:` | 1024 px | multi-column page grids |

## Spacing tokens

| Token | Phone | ≥ 640 px | Utility |
| --- | --- | --- | --- |
| `--gutter` page side padding | 16 px | 20 px | `px-gutter` (also respects the landscape safe areas) |
| `--tile-px` tile inline padding | 16 px | 24 px | `px-tile`, `p-tile` |
| `--tile-py` tile block padding | 16 px | 20 px | `py-tile`, `p-tile` |

- Pages never set their own side padding: `AppShell`'s `<main>` already applies `px-gutter` and the
  1200 px max width.
- Tiles (`bg-elev`, `rounded-xl`) use `Card` / `CardHeader` / `CardBody`, `StatTile`, `ChartCard`, or
  `p-tile` / `px-tile` when hand-built. No hard-coded `p-5`, `p-6`, `p-8`, `px-6` on tiles.
- Nested blocks inside a tile (`bg-inset`, `rounded-lg`) use 12–16 px (`p-3` / `p-4`), never another
  full tile padding.
- Text never touches a tile edge: at least `--tile-px` between text and the tile's edge.

## Width rules

- Grid and flex children that hold text or charts get `min-w-0` so they can shrink.
- No fixed pixel widths on content (`w-[340px]` …) below `sm:`; use `w-full max-w-[…]`. Popovers and
  sheets are capped with `max-w-[calc(100vw-2rem)]`.
- Never use `100vw` for layout widths (it includes the scrollbar); use `w-full`.
- Long text wraps (`break-words`, `text-pretty`); `truncate` is only for secondary one-line captions
  and list rows that link to the full value. Tile titles wrap; page titles wrap.
- Wide tables sit in `overflow-x-auto` with the cell text at least `px-1` from the tile edge; prefer a
  stacked list on phones when a table has more than 4 columns.
- Horizontal chip / tab strips scroll inside themselves (`AnimatedTabs` does this); they never widen
  the page.
- 2-up stat grids (`grid-cols-2`) are the phone default. Stat numbers are 28 px on phones, 32 px from
  `sm:`; the unit wraps under the number instead of overflowing (`StatTile` / `SpecBlock` handle it).

## Charts

- Always render through `EChart` inside `ChartCard` (or a `Card`): the chart is `w-full min-w-0` and
  resizes with its container; never give a chart a pixel width.
- Heights: 200–240 px for a single series, up to 320 px for stacked telemetry. Same height on phone
  and desktop unless the chart becomes unreadable.
- Use the shared `baseOption` / `axis` / `xaxis` (labels contained, overlapping x labels hidden,
  tooltips confined to the chart) instead of ad-hoc grid/axis settings.
- Zoomable charts use `insideZoom()`: on touch screens one finger scrolls the page and pinch zooms;
  a chart must never trap page scrolling.
- Legends go below the plot, centred; at most one line on a 390 px phone.

## Navigation and safe areas

- Phones (< 768 px) use the floating **island** tab bar: rounded, glass, `--island-gap` above the
  bottom edge plus `env(safe-area-inset-bottom)`. The top nav takes over from `md:`.
- `<main>` reserves room for it with `pb-island`; floating buttons (Ask Ion, demo controls) sit above
  it with `bottom-above-island`. Anything else fixed to the bottom must do the same.
- `viewport-fit=cover` is set in `index.html`; anything touching a screen edge pads with the matching
  `env(safe-area-inset-*)`.
- Tap targets are at least 40 × 40 px.

## Checking a change

1. `pnpm dev:mock` (or `pnpm build:demo && pnpm serve:demo`), open it at 390 × 844 in light mode.
2. Check every page you touched at 390, 375 and 360 wide: no sideways scroll, no clipped text, charts
   inside their tiles, island not covering the last row.
3. Check the same pages at 1440 for regressions.
4. `pnpm smoke:demo` checks overflow at 390 px for every route and tab.
