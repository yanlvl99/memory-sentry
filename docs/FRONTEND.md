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
it) and fails if the bundle exceeds 60 KB, if the installer's token
placeholder is not present exactly once in its declaration line, or if the
top-level `render()` Spicetify calls is missing. `scripts/build-package.ps1`
runs the same build and stages only `index.js`, `manifest.json` and
`style.css` into the MSI.

## Contract v1

The loopback API is versioned. Every JSON response carries
`"contractVersion": 1`; errors also carry a machine-readable `errorCode`
next to the human `error` message. `app/src/contract.ts` decodes payloads by
hand at the trust boundary: a different contract version is an
*incompatible* state with its own screen, malformed fields fail closed with
the field path, and unknown fields are ignored so a v1 server can grow.
`contract/fixtures/` holds payloads shared by the Rust contract test and the
TypeScript decoder tests, so both sides read the same wire shape.

Endpoints, settings, triggers and the episode policy are unchanged from the
JavaScript app; this is a presentation and typing change, not a behavior one.

## Layout and accessibility decisions

The page follows the host it lives in, not a generic dashboard template:
Spotify's surfaces (near-black `--spice-*` tokens, 14 px text, 20-24 px
titles, pill controls, white selected chips/segments, green only for the
on-state of a switch, the status dot and slider fill) and dense desktop
utilities (44 px role rows, 32 px controls, sentence-case column headers,
tabular numbers right-aligned in fixed columns).

Three screens share one header: Overview (summary, composition bar and
roles), Settings (background triggers, delay/refresh, safety) and
Diagnostics (measurements, process table, activity, About and update
check). Navigation is underlined tabs rendered inside the page — the
pattern Spicetify's Marketplace and Stats use, and the one Marketplace
moved to after Spotify 1.3.3 removed the topbar wrapper its tabs used to
portal into. No second sidebar (Spotify already has one), no segmented
pill as navigation (that is a mode switch), and switching tabs never
refetches: state stays mounted. The header carries the product mark (its
own composition bar in a rounded square), the installed version, the
connection state, Copy diagnostics and the official Octicons
mark-github glyph (20 px in a circular 32 px target, the host's icon
button shape at Primer's control size) linking to GitHub issues. There
is no footer.

When GitHub Releases has a newer version than the installed server, an
update bar appears under the navigation on every screen and a dot marks
the Diagnostics tab; opening it shows a dedicated update screen with
the version jump, plain-text release notes, Download update (the x64
MSI asset), View release and Later. Later dismisses that version only.
Diagnostics > About always shows the installed and latest versions with
a manual check. The check reads the public GitHub release feed once per
installed version, fails silently offline, and never downloads or
installs by itself.

The summary keeps the composition bar: a 24 px stacked bar, one segment
per process in role order, segments identified by the matching role dots
in the table below rather than a separate legend, each segment opening
its role. Around it, the generated-UI tells are removed: no uppercase
eyebrow over the total (sentence-case label, 32 px total), no green
segmented mode or green-tinted chips (white selected, like the host), no
state column shouting green for the normal case (muted text; colour only
for over-limit/not-applied exceptions), no side-stripe banners, no
instructional hint under the bar, no circled chevrons, and section
headings in sentence case at 20 px. Settings keep their one-line
descriptions in a fixed 240 px label column with controls on one shared
track; the expanded role panel is a flat 8 px surface, not a bordered
card.

### Measured scale

No invented numbers. Every measure comes from the host or a cited system:

| Measure | Value | Origin |
| --- | --- | --- |
| Spacing steps | 4/8/12/16/24/32 px | Fluent 2 spacing tokens |
| Type | 12/16, 14/20, 16/22, 20/28, 24/32 | Fluent 2 type ramp; Spotify text sits at 14, titles 20-24 |
| Page | max 920 px, 24 px inline padding | Spotify content inset; settings column |
| Controls | 32 px tall | Fluent/Primer/Carbon default field height |
| Table rows | 44 px role, 36 px process, header 32 px | Desktop data-table density (44-48 px rows); 14/20 text + 12/12 padding |
| Settings rows | 16 px vertical padding, 240 px label column | Spotify settings rows on the 4 px grid |
| Radius | 4 px fields, 8 px surfaces, pill buttons/chips/switch | Fluent radius ramp; Spotify pill buttons, 8 px cards |
| Switch | 40x24 track, 18 px knob, 3 px inset | Spotify settings toggle proportions |
| Colours | `--spice-text/subtext/main/card/button` | Spicetify host tokens, so themes restyle the page |
| Tabs | 40 px tall, 0 12 px padding, 8 px gap, 2 px white underline | Primer UnderlineNav geometry; white because green is state/brand in the host, not navigation chrome |
| GitHub button | 32x32 px circle, 20 px glyph | Primer icon-button size; Spotify topbar icon shape; Octicons mark-github |
| Update bar | 48 px min-height, 8/16 px padding, 8 px radius, 8 px dot | WinUI InfoBar geometry; Spotify panel radius; update dot as in Spotify/VS Code/PowerToys |
| About rows | 44 px rows, 240 px label column | Same row geometry as Settings, one shared track |

Alignment is measured on the rendered mock, not eyeballed: page content
872 px inside the 920 px column (24 px padding each side), header, summary,
bar, table and settings sharing the same left and right edges, Resident
and Limit columns at the same x in header, role rows and expanded process
rows, 44 px role rows, 24 px composition bar, 32 px chips/inputs/segmented
controls and 40x24 switches.

- Targets are at least 32 px tall, focus is a visible 2 px outline, sliders
  and inputs carry labels, toggles expose `aria-pressed`/`aria-checked`, and
  `prefers-reduced-motion` disables the spinner and transitions (WCAG 2.2 AA
  target size, focus visible and contrast are the floor, not the goal).
- States are explicit: loading, server missing (setup steps), connection
  lost (last known values, auto-retry), incompatible contract, token not
  substituted, empty process list, and inline save/manual errors.
- Strings are typed (`app/src/i18n.ts`): English defines the shape and
  pt-BR must match it key for key, so a missing translation fails typecheck.
- The copied diagnostic is redacted by construction: no token, file paths,
  PIDs or track names, so it can be pasted into a GitHub issue as-is.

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
- Spicetify `--spice-*` host tokens:
  <https://deepwiki.com/spicetify/cli/4-theming-system>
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
