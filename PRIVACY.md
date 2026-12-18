# Privacy

Memory Sentry is designed to operate locally.

## Data collected

No information is uploaded by Memory Sentry. There is no telemetry endpoint, analytics SDK, crash-reporting service, or remote logging service in this project.

The server temporarily reads Windows process metadata needed to locate Spotify's process tree, estimate per-process CPU use, measure resident working sets, and verify process identity. Local dashboard metrics include process IDs, roles, working-set estimates, private-memory estimates, CPU estimates, page-fault counters, state transitions, adaptive policy decisions, and error messages.

The adaptive engine also keeps a coarse **learned usage profile**: a single busy-fraction score (0–100) per process, smoothed over time, so a rarely-used process is reclaimed sooner and a frequently-used one keeps headroom. It is keyed only by the process role and command-line shape (never a PID, never a Spotify account or any content you play), stores one small integer per process, and is used solely to tune memory limits on this PC.

## Local storage

Settings, an internal per-install access token, a recovery file listing the processes currently capped, a learned per-process usage profile (the busy scores described above), and diagnostic logs are stored under `%LOCALAPPDATA%\MemorySentryForSpicetify`. Logs are capped/rotated by the server, and the data folder (including its logs) is left in place when you uninstall, so a reinstall keeps them. No Spotify account credentials, track names, playlist data, or listening history are intentionally read or stored.

## Local API

The server binds only to `127.0.0.1`, checks the request host and Spotify HTTPS origin, and requires an internal per-install bearer token. The API is not designed to be exposed to a network interface.

## Dependencies and installation

The current server is written in Rust and builds on the MemLeash library, pinned to a fixed commit, along with the crates it pulls in; nothing is downloaded at runtime. It does not require a global Node.js installation or Koffi. Node.js 22+ may be requested temporarily only to restore limits recorded by a legacy Node-based installation. The source and installer are public so the behavior can be audited. The installer does not ask for administrator privileges and does not disable operating-system security controls.

## User control

Optimization can be switched off by selecting **Disabled** in the dashboard. When disabled or when Spotify becomes visible, the server releases the caps it applied, returning processes to the Windows default limits. The package includes an uninstaller and recovery procedure. A forced process termination or system crash can interrupt cleanup, so applied caps are recorded before they take effect and recovery is attempted on the next launch.
