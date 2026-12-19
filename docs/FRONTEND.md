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

- One column of hairline-separated sections instead of cards: header
  (connection state, copy-diagnostic and the GitHub issues contact link,
  always visible), resident-memory summary with the Enabled/Disabled mode,
  composition bar, per-role table, background settings, diagnostics, footer.
- Spacing follows a 4/8 scale; numbers use tabular figures and the resident
  column is right-aligned so values scan vertically.
- Role shading is a fixed neutral lightness scale per role, always paired
  with a text label and state tag; nothing is conveyed by colour alone,
  and the only saturated colour is the host accent. The state column
  shows the outcome only (Capped, Over limit, Partly applied, Not
  applied); Automatic/Manual mode lives in the limit column, so a
  configured-but-not-yet-applied limit never contradicts the state.
  Whole role rows expand, and expanded process rows share the parent
  grid inside a delimited panel.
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
- Dashboard hierarchy and spacing: <https://aesopanalytics.com/insights/dashboard-design-basics/>
- Interface design reference: <https://skillmd.com/skills/ariadoss/interface-design>
