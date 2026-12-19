# Frontend

The dashboard is a Spicetify Custom App written in TypeScript under `app/src/`, bundled by esbuild into the
single `app/index.js` Spicetify loads, plus `app/manifest.json` and `app/style.css`. It renders with the React
copy Spicetify hosts, so the bundle has zero runtime dependencies; TypeScript and esbuild are dev dependencies
pinned in `app/package-lock.json`.

## Build and test

From `app/` (Node.js 22+):

    npm ci --ignore-scripts && npm run typecheck && npm test && npm run build

`npm run build` writes `app/index.js` (git-ignored; the MSI build regenerates it) and fails if the bundle
exceeds 64 KB, the installer's token placeholder is not present exactly once, or the top-level `render()`
Spicetify calls is missing. `scripts/build-package.ps1` stages only `index.js`, `manifest.json` and
`style.css` into the MSI.

## Contract v2

The loopback API is versioned. Every JSON response carries `"contractVersion": 2` and an `ok` flag; errors
also carry a machine-readable `errorCode` next to the human `error` message, and the UI shows its own
localized text per code instead of the raw server string. `app/src/contract.ts` decodes payloads by hand at
the trust boundary: a different contract version or an unknown enum value (role, window state, pressure, event
level) is an *incompatible* state with its own screen; malformed or out-of-range fields fail closed with the
field path (ranges mirror the server clamps: delay 0.5-60 s, refresh 250-10000 ms, manual limits inside the
policy range); unknown fields are ignored so a v2 server can grow. All fetches, loopback and GitHub alike,
time out after 5 s. `contract/fixtures/` holds payloads shared by the Rust contract test and the TypeScript
decoder tests, so both sides read the same wire shape. A mismatched app/server pair lands on the incompatible
screen, never a half-working dashboard. `helper.architecture` (`x64`/`arm64`, reported by the server so the
update screen can offer the matching MSI) is the one exception: an unrecognised value decodes as `unknown` and
the download button falls back to the release page instead of killing the status.

## Layout and accessibility decisions

The page follows the host it lives in, not a generic dashboard template: Spotify's dark surfaces (pill
controls, white selected chips/segments, green only for a switch's on-state, the status dot and slider fill)
and dense desktop utilities (sentence-case column headers, tabular numbers right-aligned in fixed columns).
Measures are in the table below.

Three screens share one header row: Overview (summary, composition bar and roles), Settings (background
triggers, delay/refresh, safety, About and update check) and Diagnostics (measurements, process table,
activity). The host sidebar already names the app, so the page has no title or version of its own: the header
carries the tabs and the GitHub issues link, and connection state only when the server is not reachable -
connected is the normal case and needs no chrome. Copy diagnostics lives where the intent is: Diagnostics,
Settings > About beside Report a problem, and the offline/incompatible panels. Product name, mark and
installed version appear once, in Settings > About; the update screen names only the new version, with the
installed one as the comparison datum. Each fact has one visible owner per screen - identity in the host,
location in the active tab, state in the first content line - and copy that merely explains the screen is
deleted, not shrunk. State text speaks only for the exception: a capped process shows none, and no over-limit
state exists (the Windows working-set cap does not allow a process above its limit). Tags are static mono data
without a pill border - pills are controls - carrying each process's `subLabel` (Renderer `#<client-id>` or
`ext`, Utility the sub-type head such as `network`) next to the role name and again on the process row, so a
role is never an anonymous group. There is no footer.

Limits are set per role or per tag through drill-in, not inline editors. The Overview role list is navigation:
each row (and each composition-bar segment) opens that role's detail page, with a back row to the list, the
role total once in the detail header, and one list whose first row is the role scope ("All Renderer
processes") followed by its processes by tag. Each limit is a value button naming its provenance ("Automatic",
"from role" or "Manual" plus the MB) with a chevron; clicking opens the limit submenu for that scope: the
inherited source and "Custom limit…" as checked choices, the custom choice revealing the number field and
Apply inside the same menu. Provenance is shown, never picked as a mode first (the VS Code settings pattern
and Primer's action-menu submenu). Tag limits win over the role limit. Processes are identified by tag, not
PID; the PID, copy, trim-this-process and trim-all-of-role actions live in the right-click / ⋯ menu. A manual
trim frees resident pages only, applies no cap and needs no trigger. Navigation is underlined tabs inside the
page (Spicetify Marketplace/Stats pattern; Marketplace moved inline after Spotify 1.3.3 removed the topbar
wrapper). No second sidebar (Spotify already has one), no segmented pill as navigation (that is a mode
switch), and switching tabs never refetches: state stays mounted. Icons are Octicons 16 and only where the
glyph does work - chevron for drill-in, arrow for back, kebab for the process menu, check for the current
limit source, copy/download/external on those actions, the official mark-github in the header. Tabs, section
labels and settings rows stay text-only: Primer's underline-nav rule is all items with icons or none, and a
gear beside "Settings" only repeats the label.

When GitHub Releases has a newer version, an Update tab with a dot joins the tab strip - one signal, no banner
repeating it; the check never switches screens or moves focus by itself. The update screen follows the
Sparkle/GitHub Desktop shape: the product mark once (no name - the host already names the app), the new
version as the only title, the installed-to-new jump and date as one muted line, plain-text release notes as
published - every line kept, never silently truncated - in a 244 px scroll viewport (keyboard-focusable
region) so a long message never pushes the actions away, then Download MSI (the installer matching
`helper.architecture`; if that asset is missing the button falls back to the release page rather than a
wrong-architecture installer) as the primary action, View release secondary and Later as a quiet link. Later
dismisses that version: the tab goes away, About still shows it. Settings > About always shows the installed
and latest versions, a manual check, and the automatic-check switch. A prerelease install reads the
`/releases` list (so the next release candidate is visible) and falls back to `/releases/latest`; a stable
install reads `/releases/latest` only. Results are cached in `localStorage` for 24 h per installed version and
reused as the offline fallback; turning the automatic check off stops the request entirely (manual checks
still work). Nothing is downloaded or installed by itself.

The summary keeps the composition bar: a 24 px stacked bar, one segment per process in role order, segments
identified by the matching role dots in the table below rather than a separate legend. Around it, the
generated-UI tells are removed: no uppercase eyebrow over the total (sentence-case label, 28 px total), no
green segmented mode or green-tinted chips (white selected, like the host; unselected trigger chips are the
host's filter-chip surface - white text on `#2a2a2a`, 14.4:1 - muted text read as disabled, and the last
active trigger is never dimmed; equal filter chips, fill alone carrying the state), no state column shouting
green for the normal case, no side-stripe banners, no instructional hint around the bar, no circled chevrons,
and section headings in sentence case at 20 px. Settings descriptions sit in the fixed label column, controls
on one shared track.

### Measured scale

No invented numbers. Every measure comes from the host or a cited system; alignment is measured on the
rendered mock, not eyeballed.

| Measure | Value | Origin |
| --- | --- | --- |
| Spacing steps | 4/8/12/16/24/32 px | Fluent 2 spacing tokens |
| Type | 12/16, 14/20, 20/28, 24/32, 28/36 total | Fluent 2 type ramp; Spotify text sits at 14, titles 20-24. No 13 px anywhere |
| Page | 920 px content, 968 px max-width incl. 24 px inline padding | Spotify content inset; settings column |
| Controls | 32 px fields/chips/segmented, 36 px buttons | Fluent/Primer/Carbon default field height; Spotify pill button |
| Table rows | 45 px role pitch, 49 px detail pitch, header pitch 33, About 44 px | Desktop data-table density (44-48 px rows) |
| Settings rows | 16 px vertical padding, 240 px label column | Spotify settings rows on the 4 px grid |
| Radius | 2 px segments/dots, 4 px fields/bar/role row, 8 px surfaces/dialog, pill buttons/chips/switch, 50% icon/dot | Fluent radius ramp; Spotify pill buttons, 8 px cards |
| Slider | 80 px end labels, 100 px value, shared track | Longest value is fractional "10,5 segundos" at 97.5 px (600 14px), longest end label 75.2 px at 12px; both ceil4 with font slack; tracks align |
| Product mark | 32-unit grid, #252525 tile rx 7, segments 8/6/4/2, gaps 2, y 11, h 10, rx 1 | Its own composition bar; `assets/memory-sentry-mark.svg` |
| Breakpoints | About stacks ≤767 px, role grid ≤725 px, settings ≤699 px, compact header ≤560 px, summary stacks ≤400 px | Each follows the content that stops fitting; tabs scroll, never wrap |
| Switch | 40x24 track, 18 px knob, 3 px inset | Spotify settings toggle proportions |
| Colours | Fixed Spotify dark palette (`#121212` page, white text, `#b3b3b3` muted, `#1ed760` accent) | Dark theme only; no light-theme variant, host themes do not restyle the page |
| Tabs | 40 px tall, 0 12 px padding, 8 px gap, 2 px white underline | Primer UnderlineNav geometry; white because green is state/brand in the host, not navigation chrome |
| Limit value / submenu | 220x36 px value button filling the 220 px limit column; 264 px menu, 40 px choices, 16 px check slot, 76 px field | Primer action-menu geometry (16 px leading visual, check for selection); menu fits "Limite personalizado…" plus value at 14/20 |
| Detail rows | 49 px pitch (48 content + 1 hairline), breadcrumb 32 px, title 24/32 | Carbon list density raised one step; the 36 px button centres at (48-36)/2 = 6 px, on integer pixels |
| GitHub button | 32x32 px circle, 20 px glyph | Primer icon-button size; Spotify topbar icon shape; Octicons mark-github |
| About rows | 44 px rows, 240 px label column | Same row geometry as Settings, one shared track |

Grid derivations (base unit 4 px; every position derived, not eyeballed):

- Page content 920 = 968 - 2*24 padding; below 768 px padding is 16, so content = viewport - 32 (448 at 480,
  288 at 320).
- Header 16 top + 40 tab = 56, hairline under the tab underline; at or below 560 px tab inset 4 and gap 2,
  because the pt-BR strip with the Update tab is wider than 448 at full padding. The strip scrolls (flex 1,
  min-width 0) instead of pushing the GitHub button to a second line at 320; the active tab is scrolled into
  view. GitHub button centre y 36 = tab centre.
- Summary 24 top + label 20 + 4 + total 36 + 8 + meta 20 + 16 bottom = 128. The mode switch (36 tall, two
  equal 1fr segments) has margin-top 24 so its centre, 24 + 18 = 42, equals the total's centre, 20 + 4 + 18.
- Composition bar 24 tall, 2 px segment gaps, proportional widths summing to 920; 16 below it, then the Roles
  head 24 + 28 title + 8 = 60, column head 32, role rows pitch 45 = 44 + 1 hairline.
- Role/detail grid: name 1fr + resident 88 + limit 220 + chevron 32 + 3*16 gaps = 920, so name = 532. Limit
  220 is exactly the value button.
- Settings: label 240 + 24 gap + control 656 = 920; label, chip and slider centres all sit 16 from the row
  content top. Chips are equal tracks: ceil4(widest label 83.8 + 2*12 padding + 2 border) = 112 each, group
  3*112 + 2*8 = 352, wrapping 2+1 below 352 + 32 page padding. Row pitch 79 EN, 95 for pt slider rows. Slider
  track = 656 - 80 - 80 - 100 - 3*8 = 372; narrow track = content - 100 - 8 (340 at 480, 180 at 320).
- Switch travel = 40 - 18 - 2*3 = 16. About single-line rows are exactly 44 (content at most 32, padding 4,
  hairline 1: 41 < 44; the two-line automatic-check row is taller); one axis 21 from the row top (1 border + 4
  padding + 16): label/text padded 6, 32 controls flush, 24 switch margined 4.
- Diagnostics fields: 4 columns, (920 - 3*24)/4 = 212 each; field height 16 + 4 + 20 = 40. Table pitch 33 = 32
  + 1, cell padding 8 vertical, 16 right except last column 0; column shares sum to 100%; the table is a
  labelled scroll region with edge shadows and a caption. Filter 352 wide (224 basis); the empty status span
  is display:none so it cannot eat the 16 gap and shorten the filter.
- Menus 264 wide, anchored right edge to the trigger's right edge, 4 below it, closing on resize. Limit
  submenu text column starts 41 from the menu edge (1 border + 8 menu padding + 8 item padding + 16 check slot
  + 8 gap), where head, choice, custom field and hint all start. Process menu text column: 1 + 4 + 12 = 17.
  Choice pitch 40, item 32.
- Update notes viewport 244 = 16 top padding + 9*24 lines + half the tenth line as the scroll affordance.
  Dialog 440 max, 24 padding, content 390 (16 padding, content 254 at 320); checkbox 18 centred on the 20 line
  by (20-18)/2 = 1 margin, inside its 32 tall label.
- Breakpoints follow the content that stops fitting, measured on the mock: About 767, role grid two-line at
  725 (name would fall under ~300 beside the fixed 388), settings 699 (control column under ~400 starves the
  slider track), compact header 560, summary stacks at 400 (pt needs 126 + 24 + 217 = 367 side by side, EN
  328; stacked height 180, mode margin drops only then). Diagnostics drops CPU/Faults at 767 so the remaining
  four columns fit 288 with wrapping headers. Hairlines are 1 px borders inside the pitches; role rows bleed 8
  px each side for the hover surface and pad 8 back, the back button bleeds 4 and the About link button 8 the
  same way.

- Targets are at least 32 px tall except the switch (isolated 40x24), the slider range (24) and composition
  segments (24 tall, width proportional; the role row below is the same action at 44), focus is a visible 2 px
  outline (never clipped by the composition bar), sliders and inputs carry labels and `aria-describedby`
  descriptions, and `prefers-reduced-motion` disables the spinner and transitions (WCAG 2.2 AA target size,
  focus visible and contrast are the floor, not the goal).
- Navigation is an APG tablist (roving tabindex, arrow/Home/End keys, `aria-controls` panels); mode and limit
  switches are radiogroups; trigger chips are checkboxes whose fill carries the state, the last active one
  `aria-disabled` instead of `disabled`. Saving, busy and offline states use `aria-disabled` plus handler
  guards so controls stay mounted and focus is never dropped. The low-limit dialog traps Tab, restores focus
  to the input, is described by its warning text, and announces only the flip to ready, not every countdown
  second. Manual limits commit on blur/Enter; empty reverts, out-of-range sets `aria-invalid` with an inline
  error. Copy actions await the clipboard and report real success or failure. External links are anchors
  labelled as opening in a new tab.
- States are explicit and coherent across tabs: loading, server missing on the first failed contact (setup
  steps), connection lost (last known values, auto-retry), incompatible contract, token not substituted, empty
  process list, a global last-error banner, and inline save/manual errors visible on the screen that caused
  them.
- Strings are typed (`app/src/i18n.ts`): English defines the shape and pt-BR must match it key for key, so a
  missing translation fails typecheck.
- The copied diagnostic is redacted by construction: no token, file paths, PIDs, track names or raw last-error
  text (only whether one exists), so it can be pasted into a GitHub issue as-is.

## Sources

- Spicetify Custom Apps <https://spicetify.app/docs/development/spicetify-creator/create-custom-apps>;
  Marketplace tabs inline after Spotify removed the topbar wrapper
  <https://github.com/spicetify/marketplace/pull/1250>
- WCAG 2.2 <https://www.w3.org/TR/WCAG22/>; non-text contrast (state identification 3:1; unselected must not
  look disabled) <https://w3c.github.io/wcag/understanding/non-text-contrast.html>
- Anti-slop catalogues (hero-metric, eyebrow, side-stripe, card-grid bans)
  <https://ao92265.github.io/claude-code-playbook/skills/design-taste-frontend/reference/anti-slop/>,
  <https://digcy.com/blog/ai-app-looks-generic>, <https://skillmd.com/skills/alpham8/ui-audit-redesign>,
  <https://www.aipatternbook.com/design-slop>
- Spotify surfaces/type/pill controls
  <https://styles.refero.design/style/cc59e195-fed0-4928-96d1-303752786073>; design tokens (near-black tiers,
  green reserved for active/primary) <https://www.shadcn.io/design/spotify>
- Work-tool numbers (14/20 body, 32 px controls, 4 px grid, radius ramp)
  <https://ui-playbook.suspense.site/systems/work-tool>; desktop data-table density and stacked bars
  <https://timgraf.com/ux-design/designing-for-data-rich-interfaces-a-comprehensive-ux-guide-to-tables-dashboards-and-data-visualization-that-actually-works/>
- Primer: UnderlineNav <https://primer.style/product/components/underline-nav/>; ActionMenu (submenu arrows,
  check for selection, icons all-or-none) <https://primer.style/product/components/action-menu/>;
  SegmentedControl <https://primer.style/product/components/segmented-control/guidelines/>; Octicons 16 and
  mark-github (MIT) <https://primer.style/foundations/icons>
- Apple HIG: toolbars (never title with the app name)
  <https://developer.apple.com/design/human-interface-guidelines/toolbars>; menus/disclosure
  <https://developer.apple.com/design/human-interface-guidelines/menus>; segmented controls
  <https://developer.apple.com/design/human-interface-guidelines/segmented-controls>
- NN/g: visual hierarchy <https://www.nngroup.com/articles/visual-hierarchy-ux-definition/>; informational
  microcopy <https://www.nngroup.com/articles/3-cs-microcopy/>
- Microsoft: app settings (About last, single column)
  <https://learn.microsoft.com/en-us/windows/apps/design/app-settings/guidelines-for-app-settings>; WinUI
  NavigationView <https://learn.microsoft.com/ro-ro/windows/apps/design/controls/navigationview>; WinUI
  InfoBar <https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/infobar>
- VS Code: webview UX (host owns chrome) <https://code.visualstudio.com/api/ux-guidelines/webviews>; settings
  overrides <https://code.visualstudio.com/docs/editing/getting-started/editor-tutorial>; copy-diagnostics
  placement <https://code.visualstudio.com/docs/supporting/faq>; Unity prefab overrides
  <https://docs.unity.com/en-us/engine/6000.0/manual/working-with-gameobjects/prefabs/override/prefab-instance-overrides>
- Carbon: overflow menu <https://v10.carbondesignsystem.com/components/overflow-menu/style/>; selectable tags
  <https://www.carbondesignsystem.com/building-blocks/core/components/tag/specifications>; Material 3 filter
  chips (checkmark dropped - empty slot decentred labels) <https://m3.material.io/components/chips/guidelines>
- Sparkle update window <https://deepwiki.com/sparkle-project/Sparkle/2.2-user-interface-system>; GitHub
  Desktop notes dialog <https://github.com/desktop/desktop/issues/5868> and update check in About
  <https://docs.github.com/en/desktop/installing-and-authenticating-to-github-desktop/updating-github-desktop>
