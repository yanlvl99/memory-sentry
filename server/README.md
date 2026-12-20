# Memory Sentry server

The Rust program that limits Spotify's memory on Windows and serves the local API the dashboard
talks to: process identity checks, working-set limits, the background rules, recovery records
and per-user lifecycle.

- Behavior and safety, in user words: [docs/SERVER.md](../docs/SERVER.md).
- Build, test and debug commands: [docs/DEVELOPMENT.md](../docs/DEVELOPMENT.md#validate).
- Release gates: [docs/RELEASE_CHECKLIST.md](../docs/RELEASE_CHECKLIST.md).

The build produces `memory-sentry-server.exe`; the installer ships the same binary as
`MemorySentry.exe`. `--version` and `--self-test` do not change process memory.

The release is still in testing. Unit tests and successful compilation do not replace desktop
validation of playback, coming back to the foreground, recovery and uninstall.
