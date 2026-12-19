# Privacy

Memory Sentry is designed to operate locally.

## Data collected

No telemetry is collected by Memory Sentry. There is no analytics SDK, crash-reporting service, or remote logging service in this project. The one outbound request the dashboard makes is the update check described below; it can be turned off.

The server temporarily reads Windows process metadata needed to locate Spotify's process tree, estimate per-process CPU use, measure resident working sets, and verify process identity. Local dashboard metrics include process IDs, roles, working-set estimates, private-memory estimates, CPU estimates, page-fault counters, state transitions, episode policy decisions, and error messages.

## Local storage

Settings, an internal per-install access token, a recovery file listing the processes currently capped, and diagnostic logs are stored under `%LOCALAPPDATA%\MemorySentryForSpicetify`. Logs are capped/rotated by the server, and the data folder (including its logs) is left in place when you uninstall, so a reinstall keeps them. No Spotify account credentials, track names, playlist data, or listening history are intentionally read or stored.

## Update check and browser storage

When the dashboard opens, it asks the public GitHub Releases API whether a newer Memory Sentry exists (a prerelease install also sees newer prereleases). That request goes to GitHub like any other web request, so GitHub sees the usual connection metadata (such as IP address and user agent); Memory Sentry sends no settings, process data, or identifiers with it, and nothing is downloaded or installed automatically. Diagnostics > About has a switch to turn the automatic check off; a manual check remains available there.

The dashboard also keeps four preferences in the browser's `localStorage` inside Spotify: debug mode on/off, the dismissed update version, whether the low-limit warning was acknowledged, and the automatic update-check switch, plus a cached update-check result (version and timestamp, reused for 24 hours and as an offline fallback). No other data is stored there. Copy buttons write to the clipboard only when clicked.

## Local API

The server binds only to `127.0.0.1`, checks the request host and Spotify HTTPS origin, and requires an internal per-install bearer token. The API is not designed to be exposed to a network interface.

## Dependencies and installation

The current server is written in Rust and builds on the MemLeash library, pinned to a fixed commit, along with the crates it pulls in; the server itself downloads nothing at runtime (the dashboard's update check above only reads release metadata). It does not require a global Node.js installation or Koffi. Node.js 22+ may be requested temporarily only to restore limits recorded by a legacy Node-based installation. The source and installer are public so the behavior can be audited. The installer does not ask for administrator privileges and does not disable operating-system security controls.

## User control

Optimization can be switched off by selecting **Disabled** in the dashboard; see the [episode policy](docs/SERVER.md#current-behavior). The package includes an uninstaller and recovery procedure. A forced process termination or system crash can interrupt cleanup, so applied caps are recorded before they take effect and recovery is attempted on the next launch.
