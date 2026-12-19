# Privacy

Memory Sentry runs on your PC. The only automatic request it makes outside your PC is the update check below, and you can turn that off; the dashboard also talks to the local server on `127.0.0.1`.

## Data collected

Memory Sentry collects no telemetry. There is no analytics SDK, crash reporting, or remote logging in this project.

The server temporarily reads Windows process metadata needed to locate Spotify's process tree, estimate per-process CPU use, measure resident working sets, and verify process identity. The dashboard shows roles, working-set and private-memory estimates, CPU estimates, page-fault rates, window state, and recent activity, all from the local server; process IDs appear only in the process menu and the debug table.

## Local storage

Settings, an internal per-install access token, a recovery file listing the processes currently capped, and diagnostic logs are stored under `%LOCALAPPDATA%\MemorySentryForSpicetify`. Each log file is rotated once it passes 512 KB (the previous file is kept next to it). The data folder, logs included, stays in place when you uninstall, so a reinstall keeps them — except the access token, which is erased on uninstall and regenerated on reinstall; the settings copies that can hold it are deleted, and a settings file that cannot be parsed is deleted instead of kept. Spotify account credentials, track names, playlist data and listening history are not read or stored.

## Update check and browser storage

When the dashboard opens, it asks the public GitHub Releases API whether a newer Memory Sentry exists (a prerelease install also sees newer prereleases). GitHub sees your IP address and user agent, as with any web request. Memory Sentry sends no settings, process data or identifiers with it, and nothing is downloaded or installed automatically. Settings > About has a switch to turn the automatic check off; a manual check remains available there.

The dashboard keeps five things in the browser's `localStorage` inside Spotify: debug mode on/off, the dismissed update version, whether the low-limit warning was acknowledged, the automatic update-check switch, and the last update-check result (version, notes and timestamp, reused for 24 hours; if a later check fails, the last result is shown). Nothing else is stored there. Copy buttons write to the clipboard only when clicked. The Report issue button opens a prefilled GitHub issue form in your browser, carrying the version block and the redacted diagnostic in the URL; you review and edit it there, and nothing is submitted until you send the form.

## Local API

The server binds only to `127.0.0.1`, checks the request host and Spotify HTTPS origin, and requires an internal per-install bearer token. The API is not designed to be exposed to a network interface.

## Dependencies and installation

The server is Rust, built on the MemLeash library pinned to a fixed commit. The server downloads nothing at runtime; the update check above is the dashboard asking GitHub Releases. It does not need Node.js or Koffi, except that Node.js 22+ may be asked for once to restore limits recorded by an old Node-based install. The source and installer are public. The installer does not ask for administrator privileges and does not disable operating-system security controls.

## User control

Optimization can be switched off by selecting **Disabled** in the dashboard; see the [episode policy](docs/SERVER.md#current-behavior). The package includes an uninstaller and recovery procedure. A forced process termination or system crash can interrupt cleanup, so applied caps are recorded before they take effect and recovery is attempted on the next launch.
