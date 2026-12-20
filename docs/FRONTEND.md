# Frontend

The dashboard is a Spicetify Custom App in TypeScript under `app/src/`. esbuild bundles it into
the single `app/index.js` Spicetify loads, next to `app/manifest.json` and `app/style.css`. It
uses the React copy Spicetify provides, so the bundle has no runtime dependencies.

UI words are plain on purpose: process "types" (roles in code), "memory in use", "release
memory now", "Details". Internal names stay in code and on the wire.

## Build and test

The commands live in [DEVELOPMENT.md](DEVELOPMENT.md#validate). The build writes `app/index.js`
(git-ignored; the MSI build regenerates it) and fails if:

- the bundle is over 72 KiB,
- the installer's secret placeholder is not present exactly once, or
- the top-level `render()` Spicetify calls is missing.

`scripts/build-package.ps1` puts only `index.js`, `manifest.json` and `style.css` in the MSI.

## Local API

The dashboard talks to the server over loopback HTTP.

- Every response carries a version number and an `ok` flag. Errors also carry a machine-readable
  `errorCode`; the UI shows its own text for the codes it distinguishes, and any other code
  reads as a generic error.
- `app/src/contract.ts` checks every field the UI reads. A version the dashboard does not
  understand, or an unknown role/window state/pressure/event level, shows the "versions do not
  match" screen instead.
- Malformed or out-of-range values are rejected with the field path (delay 0.5–60 s, refresh
  250–10000 ms, manual limits inside the policy range). Unknown fields are ignored.
- Requests, including reading the response body, time out after 5 s.
- The sample payloads in `contract/fixtures/` are shared by the Rust and TypeScript tests.
- One exception: an unrecognized `helper.architecture` decodes as `unknown`, and the update
  download falls back to the release page instead of offering a wrong-architecture installer.
- A missing or malformed `helper.commit` (an older server) decodes as empty: the build commit
  is unknown, not different.
- `defaultCapMB` is the automatic limit reported per process: while a background period runs it
  follows that period's locked pressure level (scarcity only escalates within a period, never
  relaxes); with none running it previews the current pressure. `pressureLevel` stays the
  instantaneous reading.
- The measurements block keeps its wire name `telemetry`, so dashboard and server from different
  releases still decode each other. The copied details call it `measurements`.

## Screens

Three screens share one header:

- **Overview** — memory in use, composition bar, process types.
- **Settings** — background triggers, delay/refresh, limits and risks, About and update check.
- **Details** — Copy details, plus a Debug mode switch. Measurements, the process table
  (with PIDs) and activity show only with Debug mode on.

The header has the tabs and a GitHub link. It shows a Disabled pill while Memory Sentry is off
(clicking it turns it back on), and connection state only when the server cannot be reached.

### Feedback

- Work in flight (saving, activating, deactivating, releasing memory, limit actions) shows a
  spinner pill in the header. A settings save then reads "Saved." in the same pill for 1.2 s.
- Releasing memory, limit changes, copy, a manual update check, activation and reconnection
  announce through Spotify's notification (4 s for success, 8 s for errors).
- Deactivation does not announce: the Disabled pill and the switch already show it.
- If the host notification is missing or throws, the same text falls back to the banner.
- No notification replaces or clears a save/action error banner. A failed save or action stays
  as a banner until the next save/action attempt.
- Validation stays inline in its menu. An automatic update check only adds the Update tab.

### Limits and process menus

Limits are set per role or per tag ([SERVER.md](SERVER.md#when-limits-apply) says which wins).

- Each role row (and composition-bar segment) opens that role's page: "All processes" (the role
  limit) first, then the processes by tag.
- Each limit button names its source ("Automatic", "From type", or "Manual" plus the MB) and
  opens a menu with the inherited choice and "Custom limit".
- A scope whose processes carry distinct automatic defaults (an active audio session raises one
  to the audio value) shows them all, joined with " / ". The low-limit warning compares against
  the highest automatic value in the scope, whichever process opened the menu.
- Processes are named by tag, not PID. The PID, copy, release-memory-this-process and
  release-memory-all-of-the-role live in the right-click / ⋯ menu.
- Hovering or focusing a segment shows that process in a tooltip. Right-clicking it, or pressing
  ContextMenu / Shift+F10, opens the process menu.
- Tooltip and menu values follow the status refresh while they stay open. A menu closes when its
  process exits (the role menu when the role's last process does). Tab closes a menu and moves
  on from its trigger instead of trapping focus inside it.
- Menus flip near an edge and are measured after rendering against the page and viewport with an
  8 px margin, because the host can offset fixed positioning.
- Scrolling or resizing closes menus and the tooltip; scrolling inside a menu does not.
- Release-memory items are disabled while Memory Sentry is off, busy or unreachable; copying the
  PID stays available.
- "Not applied" is a warning only when the selected background state should be limited right now.

### Updates

- When GitHub Releases has a newer version — or the same version built from a different commit —
  an Update tab with a dot appears. Nothing switches screens or moves focus by itself.
- The same-version case needs both commits known. The server reports its build commit as
  `helper.commit` (empty on a local build), and the release body carries a build-commit marker
  the release workflow rewrites on every publish. Re-releasing under an existing tag does not
  move the tag's target commit, so that target is only a fallback for releases without a marker,
  and a branch target names no build. A lower version never counts either.
- The update screen shows the installed and new versions, the release notes as plain text (first
  50 lines), Download installer (matching `helper.architecture`, or the release page when that
  asset is missing or the architecture is unknown), View release, and Later. Later dismisses
  that build, so a re-release under the same version shows again.
- Settings → About shows the installed version, a manual check and the automatic-check switch.
  Copy versions includes the short build commit when known.
- A prerelease install reads the `/releases` list and falls back to `/releases/latest`; a stable
  install reads `/releases/latest` only.
- Results are cached in `localStorage` for 24 h per installed version and commit. Fresh and
  cached results pass the same check before use: the release page names that version, the
  download is that page or the matching-architecture MSI under the same tag (the page when the
  architecture is unknown), the published date is a real date, and a cache timestamp in the
  future is discarded.
- Nothing downloads or installs by itself.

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
| Slider | 80 px end labels, 100 px value, shared track; ends drop below 332 px slider width (container query, pane not viewport) | Longest values measured: "10,5 segundos" 97.5 px, end label 75.2 px; ceil4 with slack. Min = 80+48 track+80+100+3×8 gaps = 332 |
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

At 320 px:

- The content column is 288 px (16 px padding each side). The header wraps instead of scrolling
  sideways, so no screen scrolls horizontally.
- The composition bar is 24 px tall with 2 px gaps.
- Settings chips are equal 112 px tracks (widest label 83.8 + padding + border, ceil4), so the
  group is 352 px and wraps 2+1 below that plus page padding.
- The update notes area is 244 px: 16 px top padding, nine 24 px lines, and half the tenth line
  so it is obvious the list scrolls.
- The low-limit dialog is 440 px max with 24 px padding (16 px at 320 px).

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
- Scroll areas (update notes, details table) are keyboard-focusable only when they actually
  overflow.
- Busy and offline states use `aria-disabled` plus handler guards, so controls stay mounted
  and focus is not dropped. The low-limit dialog traps Tab, restores focus to the field, and
  announces only when the wait is over.
- Manual limits commit with Apply or Enter, never on blur; empty or out-of-range sets
  `aria-invalid` with an inline error. Copy actions report success or failure. External
  links say they open in a new tab.
- States are explicit: loading, server missing (setup steps), connection lost (last known values,
  auto-retry), version mismatch, token not substituted, and empty process list.
- Strings are typed in `app/src/i18n.ts`: English defines the shape and pt-BR must match it key for
  key, so a missing translation fails typecheck.
- The copied details contain no token, file paths, PIDs, track names or raw error text, so it can
  be pasted into a GitHub issue as-is. The Debug mode copies (Copy status JSON, Copy activity log) are
  raw instead, PIDs included; review them before sharing.

## Sources

- Spicetify Custom Apps <https://spicetify.app/docs/development/spicetify-creator/create-custom-apps>;
  showNotification <https://spicetify.app/docs/development/api-wrapper/functions/show-notification>;
  Material 3 snackbar <https://m3.material.io/components/snackbar/guidelines> (one at a time,
  low priority, inline feedback alongside auto-dismiss);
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
