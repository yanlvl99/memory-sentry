# Frontend

The dashboard is a Spicetify Custom App in TypeScript under `app/src/`. esbuild bundles it into the
single `app/index.js` Spicetify loads, next to `app/manifest.json` and `app/style.css`. It uses the React
copy Spicetify provides, so the bundle has no runtime dependencies.

## Build and test

From `app/` (Node.js 22+):

    npm ci --ignore-scripts && npm run typecheck && npm test && npm run build

`npm run build` writes `app/index.js` (git-ignored; the MSI build regenerates it) and fails if the bundle
is over 64 KB, the installer's token placeholder is not present exactly once, or the top-level `render()`
Spicetify calls is missing. `scripts/build-package.ps1` puts only `index.js`, `manifest.json` and
`style.css` in the MSI.

## Local API

The dashboard talks to the server over loopback HTTP. Every response carries a version number and an
`ok` flag; errors also carry a machine-readable `errorCode`, and the UI shows its own text for each code
instead of the server's message. `app/src/contract.ts` checks every field the UI reads: a version the
dashboard does not understand, or an unknown role/window state/pressure/event level, shows the
"versions do not match" screen instead. Malformed or out-of-range values
are rejected with the field path (delay 0.5-60 s, refresh 250-10000 ms, manual limits inside the policy
range). Unknown fields are ignored. Requests time out after 5 s. The sample payloads in
`contract/fixtures/` are shared by the Rust and TypeScript tests. One exception: an unrecognized
`helper.architecture` decodes as `unknown`, and the update download falls back to the release page
instead of offering a wrong-architecture installer.

## Screens

Three screens share one header: Overview (resident total, composition bar, roles), Settings (background
triggers, delay/refresh, limits and risks, About and update check) and Diagnostics (measurements,
process table, activity). Spotify's sidebar already names the app, so the page has no title or version
of its own; the header has the tabs and a GitHub link to the repository home page. It shows a compact
Disabled pill while Memory Sentry is off (clicking it turns Memory Sentry back on), and connection
state only when the server cannot be reached. Feedback uses one surface per event. Work in flight (saving, activating, deactivating, trim and
limit actions) shows a spinner pill in the header; a settings save then reads "Saved." in the same
pill for 1.2 s instead of stacking host notifications. Completed actions with no visible trace
(activated, deactivated, trim, limits, copy, a manual update check and reconnection after a lost
connection) use Spotify's own notification through Spicetify, 4 s for success and 8 s for errors;
if the host has no notification function, the same text falls back to the banner. A failed save or
action is a banner above every screen until the next attempt, validation stays inline in its menu,
and state that stays true (Disabled, connection lost, version mismatch, server error, update
available) is a pill, banner, panel or tab, never a toast. An automatic update check only adds the
Update tab. Product name, mark and installed version appear once, in Settings > About.
Copy diagnostics sits in Diagnostics, in Settings > About next to Report a problem, and on the
offline/mismatch panels. There is no footer.

Limits are set per role or per tag. Each Overview role row (and each composition-bar segment) opens
that role's page: a back row, the role total once in the header, then one list whose first row is
"All processes" (the role limit) followed by the processes by tag. Each limit is a button naming where
it comes from ("Automatic", "From role", or "Manual" plus the MB); clicking opens a small menu with
the inherited choice and "Custom limit", which reveals the number field and Apply in the same menu.
Which limit wins, and what a manual trim does, is in [SERVER.md](SERVER.md#current-behavior).
Processes are named by tag, not PID; the PID, copy, trim this process and trim all of the role live
in the right-click / ⋯ menu. Hovering or focusing a composition-bar segment shows that process
(role and tag, resident MB and share, CPU, configured limit and state) in a tooltip; right-clicking
the segment, or pressing ContextMenu / Shift+F10 on it, opens the same process menu, whose head
shows the process (or, for a role menu, the whole role) resident MB and CPU — "—" for CPU until
every summed process has a sample. Tooltip and menu values follow the status refresh while they
stay open. Menus open at the click
or trigger, flip to the other side near an edge, and are measured after rendering against the page
and viewport with an 8 px margin (including when the limit menu expands), because the host can
offset fixed positioning. Scrolling or resizing closes menus and the tooltip; scrolling inside a
menu does not. Trim items are disabled while Memory Sentry is off, busy or offline; copying the PID stays available. Tags are plain mono text (`#7`, `ext`, `network`), not
pills, because pills are controls here. In the role rows a capped process shows no state text
(the segment tooltip is the one place that always names the state), and there is no
over-limit state: the Windows cap does not allow a process above its limit. "Not applied" is a
warning only when the selected background state should be capped right now; while disabled or in the
foreground the configured limit is shown without repeating the state on every row.

When GitHub Releases has a newer version, an Update tab with a dot appears; nothing switches screens
or moves focus by itself. The update screen shows the mark once, "Update available", the installed
version, the new version and the date on one line, the release notes as plain text (first 50 lines)
in a 244 px scroll area, then Download installer (matching `helper.architecture`, or the release page
when that asset is missing), View release, and Later. Later dismisses that version; About still shows
it. Settings > About always shows the installed and latest versions, a manual check, and the automatic
check switch. A prerelease install reads the `/releases` list so the next release candidate is
visible, and falls back to `/releases/latest`; a stable install reads `/releases/latest` only.
Results are cached in `localStorage` for 24 h per installed version, re-checked before use, and reused
when offline. Turning the automatic check off stops the request; manual checks still work. Nothing
downloads or installs by itself.

## Measured scale

| Measure | Value | Origin |
| --- | --- | --- |
| Spacing steps | 4/8/12/16/24/32 px | Fluent 2 spacing tokens |
| Type | 12/16, 14/20, 20/28, 24/32, 28/36 total | Fluent 2 type ramp; Spotify text at 14, titles 20-24. No 13 px |
| Page | 920 px content, 968 px max-width incl. 24 px inline padding | Spotify content inset |
| Controls | 32 px fields/chips/segmented, 36 px buttons | Fluent/Primer/Carbon field height; Spotify pill button |
| Mode segmented | Equal halves, 2 px padding/gap, white thumb `(100% - 6px) / 2` sliding `100% + 2px` in 160 ms (transform only, labels always bold so the track never resizes; reduced motion removes the transition) | Same 160 ms as the switch knob |
| Rows | 45 px role pitch, 49 px detail pitch, 33 px table header, 44 px About | Desktop data-table density |
| Settings rows | 16 px vertical padding, 240 px label column | Spotify settings rows on the 4 px grid |
| Radius | 2 px segments/dots, 4 px fields/bar/role row, 8 px surfaces/dialog, pill buttons/chips/switch | Fluent radius ramp; Spotify pills and 8 px cards |
| Slider | 80 px end labels, 100 px value, shared track | Longest values measured: "10,5 segundos" 97.5 px, end label 75.2 px; ceil4 with slack |
| Product mark | 32-unit grid, #252525 tile rx 7, segments 8/6/4/2, gaps 2, y 11, h 10, rx 1 | Drawn in `app.ts` as its own composition bar |
| Breakpoints | About stacks ≤767 px, role grid ≤725 px, settings ≤699 px, compact header ≤560 px, summary stacks ≤400 px | Each follows the content that stops fitting; tabs wrap, never scroll |
| Switch | 40x24 track, 18 px knob, 3 px inset | Spotify settings toggle |
| Colours | Spotify dark palette (`#121212` page, white text, `#b3b3b3` muted, `#1ed760` accent) | Dark only; host themes do not restyle the page |
| Tabs | 40 px tall, 0 12 px padding, 8 px gap, 2 px white underline | Primer UnderlineNav; green is state/brand in the host, not navigation |
| Limit button / menu | 220x36 px button in the 220 px limit column; 264 px menu, 40 px choices, 16 px check slot, 76 px field | Primer action-menu geometry; fits "Limite personalizado" plus value |
| Detail rows | 49 px pitch (48 + 1 hairline), breadcrumb 32 px, title 24/32 | 36 px button centres at (48-36)/2 = 6 px |
| Segment tooltip | 264 px wide (inner 238 = 264 − 24 padding − 2 border), 12 px padding, title + 3 rows of 20 px (114 px tall with borders); 8 px gap from the segment, clamped to the page with 8 px margins, below the segment when its top is under 130 px (114 + 8 gap + 8 margin) | Same surface radius/shadow as menus; widest row "Limite" + 16 gap + "256 MB · Não aplicado" fits the 238 px inner width at 14 px |
| GitHub button | 32x32 px circle, 20 px glyph | Primer icon-button size; Octicons mark-github |
| About rows | 44 px rows, 240 px label column | Same row geometry as Settings |

At 320 px the content column is 288 px (16 px padding each side) and the header wraps instead of
scrolling sideways, so no screen scrolls horizontally. The composition bar is
24 px tall with 2 px gaps. Settings chips are equal 112 px tracks (widest label 83.8 + padding +
border, ceil4), so the group is 352 px and wraps 2+1 below that plus page padding. The update notes
area is 244 px: 16 px top padding, nine 24 px lines, and half the tenth line so it is obvious the
list scrolls. The low-limit dialog is 440 px max with 24 px padding (16 px at 320 px).

## Accessibility

- Targets are at least 32 px tall, except the switch (40x24, isolated), the slider (24) and the
  composition segments (24 tall; the role row below opens the same page at 44). Focus is a visible
  2 px outline, inset inside menus and scroll areas so it is never clipped.
- The composition bar is one Tab stop (the first segment; ArrowLeft/Right/Home/End move between
  segments); focusing a segment shows its tooltip, described by `aria-describedby`, Escape
  dismisses it, and ContextMenu / Shift+F10 opens the process menu.
- Tabs are an APG tablist (roving tabindex, arrow/Home/End). The mode switch and the limit menu
  choices are radiogroups with roving tabindex and arrow keys; trigger chips are checkboxes, and the
  last active one is `aria-disabled` rather than `disabled`. Menu buttons carry `aria-expanded`.
- Scroll areas (update notes, diagnostics table) are keyboard-focusable only when they actually
  overflow.
- Saving, busy and offline states use `aria-disabled` plus handler guards, so controls stay mounted
  and focus is not dropped. The low-limit dialog traps Tab, restores focus to the field, and
  announces only when the wait is over.
- Manual limits commit on blur/Enter; empty reverts, out-of-range sets `aria-invalid` with an inline
  error. Copy actions report success or failure. External links say they open in a new tab.
- States are explicit: loading, server missing (setup steps), connection lost (last known values,
  auto-retry), version mismatch, token not substituted, empty process list, last-error banner, and
  inline save/limit errors on the screen that caused them.
- Strings are typed in `app/src/i18n.ts`: English defines the shape and pt-BR must match it key for
  key, so a missing translation fails typecheck.
- The copied diagnostic contains no token, file paths, PIDs, track names or raw error text, so it can
  be pasted into a GitHub issue as-is.

## Sources

- Spicetify Custom Apps <https://spicetify.app/docs/development/spicetify-creator/create-custom-apps>;
  showNotification <https://spicetify.app/docs/development/api-wrapper/functions/show-notification>;
  Material 3 snackbar <https://m3.material.io/components/snackbar/guidelines> (one at a time,
  low priority, inline feedback alongside auto-dismiss)
  Marketplace tabs inline after Spotify removed the topbar wrapper
  <https://github.com/spicetify/marketplace/pull/1250>
- WCAG 2.2 <https://www.w3.org/TR/WCAG22/>; non-text contrast
  <https://w3c.github.io/wcag/understanding/non-text-contrast.html>
- Primer: UnderlineNav <https://primer.style/product/components/underline-nav/>; ActionMenu
  <https://primer.style/product/components/action-menu/>; SegmentedControl
  <https://primer.style/product/components/segmented-control/guidelines/>; Octicons
  <https://primer.style/foundations/icons>
- Apple HIG: toolbars <https://developer.apple.com/design/human-interface-guidelines/toolbars>; menus
  <https://developer.apple.com/design/human-interface-guidelines/menus>; segmented controls
  <https://developer.apple.com/design/human-interface-guidelines/segmented-controls>
- Microsoft: app settings <https://learn.microsoft.com/en-us/windows/apps/design/app-settings/guidelines-for-app-settings>;
  WinUI NavigationView <https://learn.microsoft.com/en-us/windows/apps/design/controls/navigationview>;
  InfoBar <https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/infobar>
- VS Code: webview UX <https://code.visualstudio.com/api/ux-guidelines/webviews>; settings overrides
  <https://code.visualstudio.com/docs/editing/getting-started/editor-tutorial>
- Carbon: overflow menu <https://v10.carbondesignsystem.com/components/overflow-menu/style/>; tags
  <https://www.carbondesignsystem.com/building-blocks/core/components/tag/specifications>;
  Material 3 filter chips <https://m3.material.io/components/chips/guidelines>
- GitHub Desktop update check
  <https://docs.github.com/en/desktop/installing-and-authenticating-to-github-desktop/updating-github-desktop>
