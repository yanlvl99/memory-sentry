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
Spotify's settings surfaces (near-black surfaces from `--spice-*` tokens,
14 px text, 20-24 px titles, pill buttons and filter chips, green only for
the on-state of a switch) and dense desktop utilities (40 px table rows,
32 px controls, sentence-case column headers, tabular numbers).

Anti-patterns that read as generated UI and are banned here, from the
anti-slop catalogues below: hero-metric summary (uppercase eyebrow, giant
number, supporting stats), identical cards, gradients/glass/glow, coloured
side stripes, green on every state, a paragraph explaining every control,
uniform generous spacing, one radius on everything, decorative icons,
instructional hints for controls that already look clickable, unlabelled
data-viz bars, and sliders for discrete values. The summary
is one line (label, total, meta, mode switch); the state column is blank
when the limit applied and only speaks for exceptions (over limit, not
applied); selected chips and segments are white on black like the host,
not green-tinted. Delay and refresh are short number fields, not sliders.

### Measured scale

No invented numbers. Every measure comes from the host or a cited system:

| Measure | Value | Origin |
| --- | --- | --- |
| Spacing steps | 4/8/12/16/24/32 px | Fluent 2 spacing tokens |
| Type | 12/16, 14/20, 16/22, 20/28, 24/32 | Fluent 2 type ramp; Spotify text sits at 14, titles 20-24 |
| Page | max 920 px, 24 px inline padding | Spotify content inset; settings column |
| Controls | 32 px tall | Fluent/Primer/Carbon default field height |
| Table rows | 40 px, header 32 px | Dense utility rows; 14/20 text + 10/10 padding |
| Settings rows | 12 px vertical padding, label/control grid | Spotify settings rows on the 4 px grid |
| Radius | 4 px fields, 8 px surfaces, pill buttons/chips/switch | Fluent radius ramp; Spotify pill buttons, 8 px cards |
| Switch | 40x24 track, 18 px knob, 3 px inset | Spotify settings toggle proportions |
| Colours | `--spice-text/subtext/main/card/button` | Spicetify host tokens, so themes restyle the page |

Alignment is measured on the rendered mock, not eyeballed: page content
872 px inside the 920 px column (24 px padding each side), header, summary,
table and settings sharing the same left edge, Resident column starting
216 px from that edge (200 px role column + 16 px gap) at the same x in
header, role rows and expanded process rows, 40 px role rows, 57 px
settings rows (12 + 32 + 12 + hairline), 32 px chips and inputs, 40x24
switches.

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
