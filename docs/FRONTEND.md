# Frontend

The dashboard is a Spicetify Custom App written in TypeScript under `app/src/`,
bundled by esbuild into the single `app/index.js` Spicetify loads, plus
`app/manifest.json` and `app/style.css`. It renders with the React copy
Spicetify hosts, so the bundle has zero runtime dependencies; TypeScript and
esbuild are dev dependencies pinned in `app/package-lock.json`.

## Build and test

From `app/` (Node.js 22+):

    npm ci --ignore-scripts
    npm run typecheck
    npm test
    npm run build

`npm run build` writes `app/index.js` (git-ignored; the MSI build regenerates
it) and fails if the bundle exceeds 64 KB, if the installer's token
placeholder is not present exactly once in its declaration line, or if the
top-level `render()` Spicetify calls is missing. `scripts/build-package.ps1`
runs the same build and stages only `index.js`, `manifest.json` and
`style.css` into the MSI.

## Contract v2

The loopback API is versioned. Every JSON response carries
`"contractVersion": 2` and an `ok` flag; errors also carry a
machine-readable `errorCode` next to the human `error` message, and the UI
shows its own localized text per code instead of the raw server string.
`app/src/contract.ts` decodes payloads by hand at the trust boundary: a
different contract version or an unknown enum value (role, window state,
pressure, event level) is an
*incompatible* state with its own screen; malformed or out-of-range fields
fail closed with the field path (ranges mirror the server clamps: delay
0.5-60 s, refresh 250-10000 ms, manual limits inside the policy range);
unknown fields are ignored so a v2 server can grow. All fetches, loopback
and GitHub alike, time out after 5 s.
`contract/fixtures/` holds payloads shared by the Rust contract test and the
TypeScript decoder tests, so both sides read the same wire shape.

Per-tag manual limits and manual trim actions are typed in the decoder; a
mismatched app/server pair lands on the incompatible screen, never a
half-working dashboard. `helper.architecture` (`x64`/`arm64`, reported by
the server so the update screen can offer the matching MSI) is the one
exception: an unrecognised value decodes as `unknown` and the download
button falls back to the release page instead of killing the status.

## Layout and accessibility decisions

The page follows the host it lives in, not a generic dashboard template:
Spotify's dark surfaces (fixed near-black palette, 14 px text, 20-24 px
titles, pill controls, white selected chips/segments, green only for the
on-state of a switch, the status dot and slider fill) and dense desktop
utilities (44 px role rows, 32 px controls, sentence-case column headers,
tabular numbers right-aligned in fixed columns).

Three screens share one header row: Overview (summary, composition bar and
roles), Settings (background triggers, delay/refresh, safety, About and
update check) and Diagnostics (measurements, process table, activity).
The host sidebar already names the app, so the page has no title or version
of its own: the header row carries the tabs and the GitHub issues link,
and connection state only when the server is not reachable - connected is
the normal case and needs no chrome, so the header speaks only for the
exception (reconnecting, waiting, unavailable). Copy diagnostics is not
header chrome either: it lives where the intent is, in Diagnostics, in
Settings > About beside Report a problem, and in the offline/incompatible
panels. Product name, mark and installed version
appear once, in Settings > About; the update screen names only the
new version, with the installed one as the comparison datum. Each fact has
one visible owner per screen - identity in the host, location in the active
tab, state in the first content line - and copy that merely explains the
screen (hints under headings, permanent "saved automatically", a summary
of the sections below) is deleted, not shrunk. State columns speak only for
the exception: a capped process shows no state text. Tags are static mono
data without a pill border; pills are controls.
Limits are set per role or per tag through drill-in, not inline editors.
The Overview role list is navigation: each row (and each composition-bar
segment) opens that role's detail page, with a back row to the list, the
role total once in the detail header, and one list whose first row is the
role scope ("All Renderer processes") followed by its processes by tag.
Each limit is a value button naming its provenance ("Automatic",
"from role" or "Manual" plus the MB) with a chevron; clicking opens the
limit submenu for that scope: the inherited source and "Custom limit…"
as checked choices, the custom choice revealing the number field and
Apply inside the same menu. Provenance is shown, never picked as a mode
first - the VS Code settings pattern (modified marker plus gear-menu
reset) and Primer's action-menu submenu, where arrows move between menu
and submenu and a check marks the current selection. Tag limits win over
the role limit. Processes are identified by tag, not PID; the PID, copy,
trim-this-process and trim-all-of-role actions live in the right-click /
⋯ menu. A manual trim frees resident pages only, applies no cap and
needs no trigger. Navigation is underlined tabs rendered inside the page — the
pattern Spicetify's Marketplace and Stats use, and the one Marketplace
moved to after Spotify 1.3.3 removed the topbar wrapper its tabs used to
portal into. No second sidebar (Spotify already has one), no segmented
pill as navigation (that is a mode switch), and switching tabs never
refetches: state stays mounted. Icons are Octicons 16 and only where the
glyph does work - chevron for drill-in, arrow for back, kebab for the
process menu, check for the current limit source, copy/download/external
on those actions, the official mark-github in the header. Tabs, section
labels and settings rows stay text-only: Primer's underline-nav rule is
all items with icons or none, and a gear beside "Settings" only repeats
the label. There is no footer.

When GitHub Releases has a newer version than the installed server, an
Update tab with a dot joins the tab strip - one signal, no banner
repeating it; the check never switches screens or moves focus by itself. The update screen follows the Sparkle/GitHub Desktop
shape: the product mark once (no name - the host already names the app),
the new version as the only title, the installed-to-new jump and date as
one muted line, plain-text release notes as published on GitHub - every
line kept, never silently truncated - on a raised surface spanning the
page column with a 244 px scroll viewport (16 top padding, nine 24 px
lines, half the tenth as the affordance, keyboard-focusable region) so a long message
never pushes the actions away, then
Download MSI (the installer matching `helper.architecture`; if that
asset is missing the button falls back to the release page rather than a
wrong-architecture installer) as the primary action, View release
secondary and Later as a quiet link. Later dismisses that version: the tab
goes away, About still shows it. Settings >
About always shows the installed and latest versions, a manual check, and
the automatic-check switch. A prerelease install reads the `/releases`
list (so the next release candidate is visible) and falls back to
`/releases/latest`; a stable install reads `/releases/latest` only.
Results are cached in `localStorage` for 24 h per installed version and
reused as the offline fallback; turning the automatic check off stops
the request entirely (manual checks still work). Nothing is downloaded
or installed by itself.

The summary keeps the composition bar: a 24 px stacked bar, one segment
per process in role order, segments identified by the matching role dots
in the table below rather than a separate legend, each segment opening
its role. Around it, the generated-UI tells are removed: no uppercase
eyebrow over the total (sentence-case label, 28 px total), no green
segmented mode or green-tinted chips (white selected, like the host;
unselected trigger chips are the host's filter-chip surface - white text
on `#2a2a2a`, 14.4:1 - because muted text on the page background read as
disabled, and the last active trigger is never dimmed; the three toggles
are equal filter chips - 32 px tall, 12 px side padding,
8 px gap, label centred, no check glyph, fill alone carrying the state -
because filling the control column made each chip 213.3 px wide for a
~84 px label), no
state column shouting green for the normal case (muted text; colour only
for the not-applied exception; a capped process cannot sit above its
limit, the Windows working-set cap does not allow it, so no such state
exists in the UI), no side-stripe banners, no
instructional hint around the bar, no circled chevrons, and section
headings in sentence case at 20 px. Settings keep their one-line
descriptions in a fixed 240 px label column with controls on one shared
track; the expanded role panel is a flat 8 px surface, not a bordered
card.

### Measured scale

No invented numbers. Every measure comes from the host or a cited system:

| Measure | Value | Origin |
| --- | --- | --- |
| Spacing steps | 4/8/12/16/24/32 px | Fluent 2 spacing tokens |
| Type | 12/16, 14/20, 20/28, 24/32, 28/36 total | Fluent 2 type ramp (caption/body/title/large title); Spotify text sits at 14, titles 20-24. No 13 px anywhere |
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
| Limit value / submenu | 220x36 px value button filling the 220 px limit column; 264 px menu, 40 px choices, 16 px check slot, 76 px field | Primer action-menu geometry (16 px leading visual, check for selection); field width from the existing input; menu fits "Limite personalizado…" plus value at 14/20 |
| Detail rows | 49 px pitch (48 content + 1 hairline), breadcrumb 32 px, title 24/32 | Carbon list density raised one step; the 36 px button centres at (48-36)/2 = 6 px, on integer pixels |
| GitHub button | 32x32 px circle, 20 px glyph | Primer icon-button size; Spotify topbar icon shape; Octicons mark-github |
| About rows | 44 px rows, 240 px label column | Same row geometry as Settings, one shared track |

### Grid arithmetic

Every position is derived, not eyeballed. Base unit 4 px (Fluent 2 spacing
ramp 4/8/12/16/20/24/32); type 12/16, 14/20, 20/28, 24/32, 28/36.

- Page: content 920 = 968 max-width - 2*24 padding. Below 768 px padding
  is 16, so content = viewport - 32 (448 at 480, 288 at 320).
- Header: 16 top padding + 40 tab = 56, hairline under the tab underline.
  Tab text inset 12, gap 8; at or below 560 px inset 4 and gap 2, because
  the pt-BR strip with the Update tab is wider than 448 at full padding.
  The strip is flex 1 with min-width 0 so it scrolls instead of pushing
  the GitHub button to a second line at 320, and the active tab is
  scrolled into view. GitHub button 32x32 at the right edge, centre on
  the same x as the 32 px chevron/kebab column below it, centre y 36 =
  tab centre (actions margined 4: 16 + 4 + 16).
- Summary: 24 top + label 20 + 4 + total 36 + 8 + meta 20 + 16 bottom =
  128. The mode switch is 36 tall (32 segment + 2*2 padding) in two equal
  1fr segments; its top margin is 24 so its centre, 24 + 18 = 42, equals
  the total's centre, 20 + 4 + 18 = 42.
- Composition bar 24 tall, 2 px segment gaps, proportional widths summing
  to 920; 16 below it, then the Roles head 24 + 28 title + 8 = 60, column
  head 32, role rows pitch 45 = 44 + 1 hairline.
- Role/detail grid: name 1fr + resident 88 + limit 220 + chevron 32 +
  3*16 gaps = 920, so name = 532. Resident 88 holds the widest value plus
  the 24 column gutter; limit 220 is exactly the value button, no slack.
  Detail pitch 49 = 48 + 1; button inset (48-36)/2 = 6.
- Settings: label 240 + 24 gap + control 656 = 920. Label first line
  centre is 6 + 10 = 16 from the row content top, where 6 = (32-20)/2;
  chip centre is 32/2 = 16, slider centre is 4 margin + 24/2 = 16 - all
  three on the same axis. Chips are equal tracks: ceil4(widest label
  83.8 + 2*12 padding + 2 border) = 112 each, group 3*112 + 2*8 = 352,
  wrapping 2+1 below 352 + 32 page padding instead of squeezing (320 px,
  height stays 32). Settings row pitch 79 EN; pt hints wrap in the 240
  label column and slider rows are 95 - same axis, taller block.
  Slider track = 656 - 80 - 80 - 100 - 3*8 = 372; narrow track =
  content - 100 - 8 (340 at 480, 180 at 320).
- Switch 40x24, knob 18, inset 3: travel = 40 - 18 - 2*3 = 16.
- About rows are 44 with the hairline as the top border of the next row
  (pitch 44); content at most 32, padding 4, so 32 + 8 + 1 = 41 < 44 and
  single-line rows are all exactly 44 (the two-line automatic-check row
  is taller). One axis 21 from the row top (1 border + 4 padding + 16):
  label/text padded 6, 32 controls flush, 24 switch margined 4.
- Diagnostics fields: 4 columns, (920 - 3*24)/4 = 212 each, pitch 236;
  field height 16 + 4 + 20 = 40. Table pitch 33 = 32 + 1, cell padding
  8 vertical, 16 right except last column 0; column shares sum to 100%.
  Filter 352 wide (224 basis) on the 4 px grid; the empty status span is
  display:none so it cannot eat the 16 gap and shorten the filter.
- Menus 264 wide, anchored right edge to the trigger's right edge, 4 below
  it, closing on resize. Limit submenu text column: 1 border + 8 menu
  padding + 8 item padding + 16 check slot + 8 gap = 41 from the menu
  edge, where head, choice, custom field and hint all start. Process
  menu text column: 1 + 4 + 12 = 17. Choice pitch 40, item pitch 32.
- Update notes viewport 244 = 16 top padding + 9*24 lines + half the
  tenth line showing as the scroll affordance. Dialog 440 max, 24
  padding, 1 border each side, content 390 (16 padding, content 254 at
  320); checkbox 18 centred on the 20 line by (20-18)/2 = 1 margin,
  inside its 32 tall label.
- Breakpoints follow the content that stops fitting, measured on the
  mock: About stacks at 767, the role grid goes two-line at 725 (name
  would fall under ~300 beside the fixed 388 of resident/limit/chevron/
  gaps), settings stack at 699 (control column under ~400 starves the
  slider track), compact header at 560 (pt-BR tab strip wider than the
  content column at full padding), summary stacks at 400 (pt needs
  126 + 24 + 217 = 367 of content side by side, EN 328; one breakpoint
  for both languages, stacked height 180, mode margin drops only then).
  Diagnostics table drops CPU/Faults columns at 767 so the remaining
  four fit 288 with wrapping headers. Hairlines are 1 px borders inside
  the pitches above (role 45 = 44 + 1, detail 49 = 48 + 1, settings
  row 79 = 78 + 1, table 33 = 32 + 1); role rows bleed 8 px each side
  for the hover surface and pad 8 back onto the grid, the back button
  bleeds 4 and the About link button 8 the same way.


Alignment is measured on the rendered mock, not eyeballed: page content
fills the 920 px column, header, summary, bar, table and settings sharing
the same left and right edges, Resident/Limit columns at the same x in
header, role rows and detail rows, 45 px role pitch, 49 px detail pitch,
36 px buttons, 24 px composition bar, 32 px chips/inputs and 40x24
switches. The diagnostics table is a labelled scroll region with edge
shadows, a caption, numeric PID and no trailing cell padding.

- Targets are at least 32 px tall except the switch (isolated 40x24),
  the slider range (24) and composition segments (24 tall, width
  proportional, a few px for the smallest process; the role row below
  is the same action at 44), focus is a visible 2 px outline (never
  clipped by the composition bar), sliders and inputs carry labels and
  `aria-describedby` descriptions, and `prefers-reduced-motion` disables
  the spinner and transitions (WCAG 2.2 AA target size, focus visible and
  contrast are the floor, not the goal).
- Navigation is an APG tablist (roving tabindex, arrow/Home/End keys,
  `aria-controls` panels); mode and limit switches are radiogroups;
  trigger chips are checkboxes whose fill carries the state, the last active one
  `aria-disabled` instead of `disabled`. Saving, busy and offline states
  use `aria-disabled` plus handler guards (inputs `readOnly`) so controls
  stay mounted and focus is never dropped. The low-limit dialog traps
  Tab, restores focus to the input, is described by its warning text, and
  announces only the flip to ready, not every countdown second. Manual
  limits commit on blur/Enter; empty reverts, out-of-range sets
  `aria-invalid` with an inline error. Copy actions await the clipboard
  and report real success or failure. External links are anchors labelled
  as opening in a new tab.
- States are explicit and coherent across tabs: loading, server missing
  on the first failed contact (setup steps), connection lost (last known
  values, auto-retry), incompatible contract, token not substituted,
  empty process list, a global last-error banner, and inline
  save/manual errors visible on the screen that caused them.
- Strings are typed (`app/src/i18n.ts`): English defines the shape and
  pt-BR must match it key for key, so a missing translation fails typecheck.
- The copied diagnostic is redacted by construction: no token, file paths,
  PIDs, track names or raw last-error text (only whether one exists), so
  it can be pasted into a GitHub issue as-is.

## Sources

- Spicetify Custom Apps: <https://spicetify.app/docs/development/spicetify-creator/create-custom-apps>
- WCAG 2.2: <https://www.w3.org/TR/WCAG22/>
- Anti-slop catalogue (hero-metric, eyebrow, side-stripe and card-grid bans):
  <https://ao92265.github.io/claude-code-playbook/skills/design-taste-frontend/reference/anti-slop/>
- Why generated apps look generic, and the fixes:
  <https://digcy.com/blog/ai-app-looks-generic>
- Spotify surfaces, type and pill controls:
  <https://styles.refero.design/style/cc59e195-fed0-4928-96d1-303752786073>
- Work-tool numbers (14/20 body, 32 px controls, 4 px grid, radius ramp):
  <https://ui-playbook.suspense.site/systems/work-tool>
- Spotify design tokens and surfaces (near-black tiers, pill geometry,
  green reserved for active/primary): <https://www.shadcn.io/design/spotify>
- Desktop data-table density and stacked-bar composition:
  <https://timgraf.com/ux-design/designing-for-data-rich-interfaces-a-comprehensive-ux-guide-to-tables-dashboards-and-data-visualization-that-actually-works/>
- Anti-slop audit (hero metric, uniform radius/spacing, green everywhere):
  <https://skillmd.com/skills/alpham8/ui-audit-redesign>
- Marketplace tabs inline after Spotify removed the topbar wrapper:
  <https://github.com/spicetify/marketplace/pull/1250>
- Primer UnderlineNav (view switching, 2 px indicator):
  <https://primer.style/product/components/underline-nav/>
- WinUI NavigationView (top navigation for five or fewer categories):
  <https://learn.microsoft.com/ro-ro/windows/apps/design/controls/navigationview>
- WinUI InfoBar (app-wide, non-intrusive update message):
  <https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/infobar>
- GitHub Desktop update check in About:
  <https://docs.github.com/en/desktop/installing-and-authenticating-to-github-desktop/updating-github-desktop>
- Octicons mark-github (MIT): <https://primer.style/foundations/icons>
- Apple HIG, toolbars (never title with the app name; empty title when
  redundant): <https://developer.apple.com/design/human-interface-guidelines/toolbars>
- NN/g, visual hierarchy (three sizes, two large elements, proximity,
  squint test): <https://www.nngroup.com/articles/visual-hierarchy-ux-definition/>
- NN/g, informational microcopy (every word earns its place):
  <https://www.nngroup.com/articles/3-cs-microcopy/>
- Microsoft app-settings guidelines (About last in Settings, name, icon
  and version together only there):
  <https://learn.microsoft.com/en-us/windows/apps/design/app-settings/guidelines-for-app-settings>
- VS Code webview UX guidelines (host owns chrome; do not duplicate it):
  <https://code.visualstudio.com/api/ux-guidelines/webviews>
- Design slop / context leakage (copy that explains the product instead of
  showing state): <https://www.aipatternbook.com/design-slop>
- Apple HIG, segmented controls (related choices/views, equal segments):
  <https://developer.apple.com/design/human-interface-guidelines/segmented-controls>
- Primer, SegmentedControl (apply at once; sort/filter/format):
  <https://primer.style/product/components/segmented-control/guidelines/>
- VS Code settings (modified marker, Reset Setting, overriding scopes):
  <https://code.visualstudio.com/docs/editing/getting-started/editor-tutorial>
- Unity prefab overrides (override marked, revert per property):
  <https://docs.unity.com/en-us/engine/6000.0/manual/working-with-gameobjects/prefabs/override/prefab-instance-overrides>
- Primer ActionMenu/ActionList (submenu arrows, check for selection, icons
  all-or-none per menu, trailing chevron for more options):
  <https://primer.style/product/components/action-menu/>
- Microsoft app settings (SettingsExpander one level, About last, single
  column) and list/details drill-in:
  <https://learn.microsoft.com/en-us/windows/apps/design/app-settings/guidelines-for-app-settings>
- Apple HIG menus/disclosure (submenus sparingly, one level; menu icons
  few and earning their place; context menu mirrors row actions):
  <https://developer.apple.com/design/human-interface-guidelines/menus>
- Carbon overflow menu (16 px icon, 32 px items, 16 px padding):
  <https://v10.carbondesignsystem.com/components/overflow-menu/style/>
- Octicons 16 glyphs (MIT): <https://primer.style/foundations/icons>
- WCAG non-text contrast (state identification 3:1; inactive components
  exempt, so unselected must not look disabled):
  <https://w3c.github.io/wcag/understanding/non-text-contrast.html>
- Material 3 filter chips (32 px height, 8 px gap; the checkmark was
  dropped here - an empty check slot decentred unselected labels):
  <https://m3.material.io/components/chips/guidelines>
- Carbon selectable tags (primary text when unselected, fill carries state):
  <https://www.carbondesignsystem.com/building-blocks/core/components/tag/specifications>
- Sparkle update window (notes embedded in a short scrollable viewport,
  install / later / skip actions staying put):
  <https://deepwiki.com/sparkle-project/Sparkle/2.2-user-interface-system>
- GitHub Desktop release-notes dialog overflowing its footer on long
  changelogs (the scroll region is the fix):
  <https://github.com/desktop/desktop/issues/5868>
- Copy-diagnostics placement (About/support plus error context, VS Code
  Help > Report Issue, GitHub Desktop Help > Show Logs):
  <https://code.visualstudio.com/docs/supporting/faq>

Role rows carry each process tag (`subLabel` from the classification:
Renderer `#<client-id>` or `ext`, Utility the utility sub-type head such
as `network`) as mono text next to the role name and again on the process
row, so a role is never presented as an anonymous group.
