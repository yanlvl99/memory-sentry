# Contributing

Memory Sentry supports Spotify Desktop with Spicetify on Windows 10/11 desktop, x64 and
ARM64, for one Windows user. Linux and macOS are out of scope for now; the discussion is in
[issue #118](https://github.com/yanlvl99/memory-sentry/issues/118), with no promised date.

## Before you start

- Open an issue before a large change, so the approach is agreed before you write code.
  Small fixes and doc corrections can go straight to a pull request.
- Security problems never go in a public issue. Report them through the private channel in
  [SECURITY.md](SECURITY.md).

## Setup, tests and build

Toolchain, setup, validation and packaging commands are in
[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md#validate).

Green CI proves the packages build and the policy tests pass. It does not prove anything
against a real Spotify or desktop, so say in the pull request what you tested on a real
Windows machine and what you could not test.

## Pull requests

- Target `main`, with CI green. The title must match the whole diff. Fill in the template,
  including what was not tested.
- Commits are small and granular: English [Conventional Commits](https://www.conventionalcommits.org/),
  one kind of change per commit, each one building and passing its tests on its own.
- When user-visible behavior changes, update the docs in the same pull request. Add one line
  per bullet under `Unreleased` in [CHANGELOG.md](CHANGELOG.md); never edit entries of
  versions already released.
- User-facing text uses plain words, in English and Brazilian Portuguese together: the
  READMEs, the user docs and their `.pt-BR.md` versions, and the dashboard strings. Change
  both languages in the same pull request.
