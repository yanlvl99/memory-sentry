# AGENTS.md

Stable project knowledge for anyone (human or agent) working on Memory Sentry. This file records
what does not change often. Do not use it for temporary state: current release-candidate numbers,
open issues, in-progress checklists, or benchmark readings belong elsewhere.

## What Memory Sentry is

An open-source utility that reduces Spotify Desktop's resident RAM while it runs in the background;
the episode policy lives in `docs/SERVER.md` and is not repeated elsewhere. It manages the **resident
working set** only; it does not decommit memory or reduce committed memory. The project is
experimental.

## Architecture

Two parts, never conflated:

- **Spicetify Custom App** (`app/`): the TypeScript dashboard rendered inside Spotify, bundled by
  esbuild into a single `index.js` (zero runtime dependencies; React comes from the Spicetify host).
  Source under `app/src/` (contract decoder, API client, typed i18n, UI); see `docs/FRONTEND.md`.
  It talks to the server over the versioned loopback HTTP API (contract v2, shared fixtures in
  `contract/fixtures/`).
- **Memory Sentry server** (`server/`): a separate per-user Rust process that performs the Windows
  memory operations. It is a Cargo workspace:
  - `crates/Core` (`memory-sentry-core`): platform-independent episode policy and unit tests. No
    Win32 side effects; runs on any OS.
  - `crates/Windows` (`memory-sentry-windows`): Win32 FFI for what stays local (arch check, single-instance lock, token generation).
    `#![cfg(windows)]`. Process discovery and classification, command lines, memory counters,
    working-set caps/trims/pins, window enumeration and classification, foreground and audio-session detection,
    system memory readings and the installer's process enumeration, image-path match and forced stop come from the MemLeash library, pinned by commit in
    `server/Cargo.toml`; releasing a cap returns the process to the Windows default soft limits.
  - `src/`: the `memory-sentry-server` binary. `Runtime.rs` (facade) plus in-crate modules
    `Runtime/{Setup,Store,Api,Monitor}.rs`, and `main.rs` (CLI entry: configure, monitor, launch,
    swap, uninstall). The Spotify profile is MemLeash's Chromium preset, classification only, in `Monitor.rs`.

The installer (`installer/wix/Product.wxs`) is a per-user WiX v5 MSI that ships the server
(`MemorySentry.exe`) and the Custom App. `scripts/build-package.ps1` builds it.

## Supported scope

Spotify Desktop on Windows 10/11 desktop editions, x64 and ARM64, for a single Windows user who also
has Spicetify. Windows Server, Windows 7/8/8.1, macOS and Linux are not supported. Status is
experimental and subject to revalidation.

## Validation commands (verified against the repo)

From the repository root:

```
cargo test --manifest-path server/Cargo.toml --locked
cargo build --release --manifest-path server/Cargo.toml --target x86_64-pc-windows-msvc --locked
npm --prefix app ci --ignore-scripts && npm --prefix app run typecheck && npm --prefix app test && npm --prefix app run build
```

Packaging: `scripts/build-package.ps1`. Safe, non-mutating binary checks: `--version`, `--self-test`.

## Documentation responsibilities

Keep each document to its own purpose; do not duplicate the episode policy across files.

- `README.md` — landing page: what it is, trade-off, requirements, install pointer, doc index.
- `docs/INSTALLATION.md` — install, upgrade, repair, uninstall, data/log retention.
- `docs/TROUBLESHOOTING.md` — symptoms and safe recovery steps.
- `docs/BENCHMARKING.md` — how to measure the memory/latency trade-off.
- `docs/DEVELOPMENT.md` — contributor build/test/packaging and architecture map.
- `docs/FRONTEND.md` — Custom App layout/accessibility decisions, measured scale and sources.
- `docs/RELEASE_CHECKLIST.md` — release gates following the actual pipeline.
- `docs/SERVER.md` — the server: responsibilities, MemLeash boundary, safety model, installer, status.
- `PRIVACY.md` / `SECURITY.md` — local data handling and the real security model.
- `CHANGELOG.md` — user-facing change history (Keep a Changelog; preserve past entries).

## Documentation conventions

- Project docs are written in English. Portuguese exists only as runtime UI localization in
  `app/src/i18n.ts`; do not add translated docs.
- Prefer relative links for in-repo files; verify every referenced file, image and asset exists.
- Write like a developer explaining their own software: direct, accurate, active voice, no marketing
  filler, no decorative emojis or badges, no invented quotes or numbers.
- Keep memory terminology precise: working set, private working set, commit size, page faults and
  pagefile I/O are distinct. Never describe a lower working set as memory freed, deleted or swapped.

## Source of truth and evidence

The current implementation, its tests and its configuration are the source of truth — not older docs,
previous changelog entries, or assumptions. Before stating a technical claim, trace it to the actual
execution path (a function existing does not mean it runs).

Never conflate these categories:

1. Implemented behavior.
2. Behavior actively used at runtime.
3. Behavior covered by automated tests.
4. Behavior verified on real Windows desktop systems.
5. Behavior officially supported for users.

Do not invent features, compatibility, performance results or security guarantees. CI (Linux/Windows
Rust policy tests, and Windows x64/ARM64 build + MSI packaging) proves the
package builds and the pure policy is correct; it is not an end-to-end Spotify desktop test. Real
Windows desktop validation of playback, restoration, upgrade and uninstall is still required before
calling a release stable.

## When behavior changes

Whenever user-visible behavior, installation, security or release behavior changes, update the
affected documentation in the same change. Do not blindly rewrite historical changelog entries to
match current behavior.
