# Server migration and release gate

This document tracks the move from the legacy Node.js server to the current server, which is implemented in Rust, and the remaining release-validation work. For user-facing installation steps, see [INSTALLATION.md](INSTALLATION.md); for repeatable behavior measurements, see [BENCHMARKING.md](BENCHMARKING.md).

## Current release-candidate status

The server implements process discovery, Windows working-set operations, the loopback dashboard API, per-install authentication, recovery persistence, per-user startup, and guarded upgrade/uninstall commands. The current implementation is written in Rust, with the MemLeash library (pinned by commit) providing process discovery, classification, command lines, memory counters and the working-set operations. New installations do not require Node.js or Koffi; Node.js 22+ may be needed temporarily to recover limits saved by the legacy Node.js version.

Adaptive limits apply to Spotify's process tree after the configured background delay. Every role starts pinned at a 38 MB automatic fixed limit (hard floor and ceiling together); from the first re-base or adaptive adjustment on, only the ceiling moves, with a 4 MB absolute floor, and the target ceiling is a high percentile of each identity's recent working-set demand plus a margin that depends on system memory pressure; a change needs to pass a dead band and is rate-limited to one every eight seconds. A process that faults heavily per resident megabyte, or that burns CPU while holding a small share of its ceiling, receives a relief increase and records that ceiling as its learned safe floor. Audio adapts upward to 60 MB under sustained load, never descends below 25 MB, and a renderer keeps 38 MB while the window is visible in the background. In Custom mode a manually pinned process holds a fixed floor and ceiling at the chosen value (the Audio manual default is 36 MB) while its siblings keep adapting, keyed by PID-free process identity. Pins and learned profiles persist across Spotify restarts and PID changes, while applied caps are recorded per process instance so they can be released on recovery. The same configured background delay applies to every process the engine manages.

## Important safety model

1. Each working-set change verifies the target process creation timestamp before modifying or restoring limits.
2. Each applied cap is written to recovery storage before it takes effect, so it can be released back to the Windows default limits.
3. A failed release retains recovery records and can block upgrade or uninstall.
4. The server API binds only to `127.0.0.1`, requires an internal token, and checks the Host header and Spotify HTTPS Origin.
5. The plugin does not download or execute the server.
6. Setup is per-user and does not request elevation or disable Windows security tools.
7. Logs remain local in the data folder (`%LOCALAPPDATA%\MemorySentryForSpicetify\logs`), which the uninstaller leaves in place.

Selecting **Disabled** in the dashboard stops new limits and retries pending releases while disabled. This recovery design reduces the risk of leaving a cap behind, but real Windows desktop testing is still required to validate playback continuity, foreground restoration, startup recovery, and uninstall behavior.

## Release milestones

- [x] Port the adaptive decision policy with unit tests.
- [x] Add Win32 working-set, window-state, process-identity, and token primitives.
- [x] Add the server runtime implementation, in Rust, matching the dashboard API.
- [x] Add setup/uninstall registration and legacy Node.js recovery.
- [x] Add CI policy tests and Windows x64 compile/package jobs.
- [x] Run the safe `--version` and `--self-test` commands on the Windows runner and build the validation MSI.
- [ ] Test on a real Windows 10 desktop with Spotify and Spicetify installed.
- [ ] Test on a real Windows 11 desktop with Spotify and Spicetify installed.
- [ ] Measure playback continuity, working-set changes, restore-to-interaction latency, failed process operations, restart recovery, and uninstall.
- [ ] Verify the missing-server screen and the official MSI path.

## Installer format

The installer is a per-user WiX v5 MSI. MajorUpgrade handles updates, native Repair restores the shipped files, and Windows Installer custom actions stop the previous server, integrate with Spicetify and remove the old Inno install silently, all without administrator privileges.

## Antivirus and signing

The current release is unsigned and may show SmartScreen or antivirus reputation warnings. Publish SHA-256 checksums, never instruct users to disable security tools, and evaluate code signing only after checking the program's current eligibility and trust model.
