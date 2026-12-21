# AGENTS.md

Notes for anyone working on Memory Sentry. Keep only what stays true for a while here; release
numbers, open issues and benchmark readings belong elsewhere.

## What Memory Sentry is

An open-source utility that lowers Spotify Desktop's resident RAM while it runs in the background.
How it decides when to limit is in `docs/SERVER.md`; do not repeat it elsewhere. It manages the
**resident working set** only — it does not decommit memory or reduce committed memory. The project
is still in testing.

## Architecture

Two parts, never conflated (detail in `docs/DEVELOPMENT.md`):

- **Spicetify Custom App** (`app/`): the TypeScript dashboard inside Spotify, bundled by esbuild
  into a single `index.js` with zero runtime dependencies; React comes from the Spicetify host.
  It talks to the server over a versioned loopback HTTP API; sample payloads live in
  `contract/fixtures/`. See `docs/FRONTEND.md`.
- **Memory Sentry server** (`server/`): a separate per-user Rust process that performs the
  Windows memory operations. `crates/Core` is the platform-independent limiting policy (no Win32
  side effects, runs on any OS); `crates/Windows` holds the local Win32 pieces; `src/` is the
  binary (`Runtime.rs` plus `Runtime/{Setup,Store,Api,Monitor}.rs`, `main.rs` for the CLI).
- Process discovery, classification, memory counters, working-set operations, window and audio
  detection and system memory readings come from the MemLeash library, pinned by commit in
  `server/Cargo.toml`. Releasing a limit returns the process to the Windows default soft limits.

The installer (`installer/wix/Product.wxs`) is a per-user WiX v5 MSI shipping the server
(`MemorySentry.exe`) and the Custom App. `scripts/build-package.ps1` builds it.

## Supported scope

Spotify Desktop on Windows 10/11 desktop editions, x64 or ARM64, for a single Windows user who also has
Spicetify. Windows Server, Windows 7/8/8.1, macOS and Linux are not supported. Status is in
testing and subject to revalidation.

## Validation commands

`docs/DEVELOPMENT.md` is the single owner of the validation, packaging and safe binary-check
commands; run them from there instead of copying them here.

## Documentation responsibilities

Each document has one job. Do not copy the limiting rules into several files.

- `README.md` — landing page: what it is, trade-off, requirements, install pointer, doc index.
- `docs/INSTALLATION.md` — install, upgrade, repair, uninstall, data/log retention.
- `docs/TROUBLESHOOTING.md` — symptoms and safe recovery steps.
- `docs/BENCHMARKING.md` — how to measure the memory/latency trade-off.
- `CONTRIBUTING.md` — how to contribute: scope, issue/PR flow, commit and changelog rules.
- `CODE_OF_CONDUCT.md` — expected behavior and how to report a conduct problem.
- `docs/DEVELOPMENT.md` — contributor build/test/packaging and architecture map.
- `docs/FRONTEND.md` — Custom App layout, accessibility, measured scale and sources.
- `docs/RELEASE_CHECKLIST.md` — release gates following the actual pipeline.
- `docs/SERVER.md` — user-facing behavior: when limits apply, safety, installer, status.
  Wire and payload details belong in `docs/FRONTEND.md` / `docs/DEVELOPMENT.md`, not there.
- `PRIVACY.md` / `SECURITY.md` — local data handling and the real security model.
- `CHANGELOG.md` — user-facing change history (Keep a Changelog; preserve past entries).

## Documentation conventions

- User docs are written in English and Brazilian Portuguese, kept in sync in both languages
  (README, installation, limits, troubleshooting, privacy, security). Contributor docs are
  English only. Portuguese also exists as runtime UI localization in `app/src/i18n.ts`.
- Prefer relative links for in-repo files; verify every referenced file, image and asset exists.
- Write plainly, like a developer explaining their own software. No marketing filler, no
  decorative emojis or badges (the README status, CI and latest-release badges are the exception), no invented
  quotes or numbers.
- User-facing text uses plain words (limits, process types, memory in use, release memory,
  details, secret). Internal vocabulary (episode, floor, cap, token, helper) stays in code and
  contributor docs, and old wire names stay on the wire. Even in code, prefer the plain name
  when renaming is free. Never rename wire or persisted names for style.
- Short paragraphs and bullets. No giant blocks in docs or comments; a comment says the why
  once, in a line or two.
- User docs and contributor docs are separate audiences. Do not repeat a disclaimer or a rule
  in several files; state it once where it belongs and link.
- Keep memory terminology precise: working set, private working set, commit size, page faults and
  pagefile I/O are distinct. Never describe a lower working set as memory freed, deleted or swapped.

## Source of truth and evidence

Trust the current code, its tests and its configuration over older docs or assumptions. Before
claiming something works, trace the actual execution path — a function existing does not mean it runs.

Never conflate these categories:

1. Implemented behavior.
2. Behavior actively used at runtime.
3. Behavior covered by automated tests.
4. Behavior verified on a Windows desktop.
5. Behavior officially supported for users.

Do not invent features, compatibility, performance results or security guarantees. CI proves the
package builds and the pure policy is correct; it is not a test against Spotify itself. Playback,
restore, upgrade and uninstall still need a Windows desktop before a release is called stable.

## When behavior changes

Whenever user-visible behavior, installation, security or release behavior changes, update the
affected documentation in the same change. Do not blindly rewrite historical changelog entries to
match current behavior.
