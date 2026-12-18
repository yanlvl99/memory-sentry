# Memory Sentry server

The server is the per-user Rust process that does the Windows memory work for the Spicetify Custom App: process discovery and classification, working-set limits, the loopback dashboard API, per-install authentication, recovery persistence, per-user startup, and guarded upgrade/uninstall commands. For installation steps, see [INSTALLATION.md](INSTALLATION.md); for behavior measurements, see [BENCHMARKING.md](BENCHMARKING.md).

Process discovery, classification, command lines, memory counters and the working-set operations come from the MemLeash library, pinned by commit in `server/Cargo.toml`. What stays local is the policy, the API, persistence, window-state classification and the installer's process enumeration.

## Current behavior

After the configured background delay, the server applies adaptive working-set limits across Spotify's process tree, with behavior varying by process role and identity. In Custom mode, a process can instead be pinned manually while its siblings keep adapting. Pins and learned profiles persist across Spotify restarts and PID changes, while applied caps are recorded per process instance so they can be released on recovery. The algorithm and its thresholds are described in [BENCHMARKING.md](BENCHMARKING.md), not duplicated here.

This is the behavior the current code implements, not a settled design: the policy is still being evaluated and may change.

## Safety model

1. Each working-set change verifies the target process creation timestamp before modifying or releasing limits, so a reused PID is never touched.
2. A recovery record is durable before a process's first limit: initial and manual limits are persisted before applying, while re-base and adaptive adjustments update the recorded value after applying. Releasing returns the process to the Windows default soft limits; no original limits are read or restored.
3. A failed release retains its recovery record and can block upgrade or uninstall.
4. Discovery is fail-closed: a partial scan (a skipped process, unavailable audio sessions, or every command line unreadable) is a discovery error that blocks applying or adapting until a complete pass lands, and existing limits are not released on a bad snapshot.
5. The server API binds only to `127.0.0.1`, requires a per-install token, and checks the Host header and the Spotify HTTPS Origin.
6. The Custom App does not download or execute the server; it only talks to the local API.
7. Setup is per-user and does not request elevation or disable Windows security tools.
8. Logs remain local in the data folder (`%LOCALAPPDATA%\MemorySentryForSpicetify\logs`), which the uninstaller leaves in place.

Selecting **Disabled** in the dashboard stops new limits and retries pending releases while disabled.

## Installer

The installer is a per-user WiX v5 MSI. MajorUpgrade handles updates, native Repair restores the shipped files, and Windows Installer custom actions stop the previous server and integrate with Spicetify, all without administrator privileges.

## Signing

The current release is unsigned and may show SmartScreen or antivirus reputation warnings. Releases publish SHA-256 checksums; verify the checksum and the download source instead of disabling security tools.

## Status

The project is experimental. Unit tests, cross-compilation and CI packaging do not replace real-desktop validation: playback continuity, foreground restoration, startup recovery, upgrade and uninstall behavior on real Windows 10 and 11 desktops with Spotify and Spicetify installed still need to be measured before a release is called stable.
