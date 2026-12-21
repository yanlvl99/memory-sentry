# Privacy

Português (Brasil): [PRIVACY.pt-BR.md](PRIVACY.pt-BR.md)

Memory Sentry runs on your PC and sends no usage data anywhere: no analytics, no crash
reporting, no remote logging.

The only automatic request outside your PC is the update check below, and you can turn it off.
The dashboard also talks to the memory program on this PC (`127.0.0.1`).

## What it reads

To find Spotify's processes and limit them, the program reads Windows process details: which
processes belong to Spotify, how much memory each keeps in RAM, an estimate of CPU use, and
identity checks so it never touches the wrong process.

The dashboard shows process types, memory in use, CPU estimates and window state, all from
the local program. Page-fault rates and recent activity show only with Debug mode on in
Details. Process IDs appear only in the process menu and the Debug mode table.

Spotify account credentials, track names, playlist data and listening history are not read or
stored.

## What stays on your PC

Settings, the secret created for your install, a recovery file listing the processes currently
limited, and logs are stored under `%LOCALAPPDATA%\MemorySentryForSpicetify`. A log file
past 512 KB is renamed aside (a timestamped `.previous.log`) before the next write; rotated
logs are not deleted automatically, so the folder can grow over time.

Uninstall leaves the data folder and logs in place, so a reinstall keeps them — except the
secret, which is erased along with the settings copies that can hold it. A settings file that
cannot be read is deleted instead of kept.

## Update check and browser storage

When the dashboard opens, it asks the public GitHub Releases API whether a newer Memory Sentry
exists (a prerelease install also sees newer prereleases). GitHub sees your IP address and user
agent, as with any web request.

No settings, process data or identifiers are sent with it, and nothing is downloaded or
installed automatically. Settings → About has a switch to turn the automatic check off; a manual
check stays available there.

The dashboard keeps five things in the browser storage inside Spotify: debug mode on/off, the
dismissed update version, whether the low-limit warning was acknowledged, the automatic
update-check switch, and the last update-check result (version, notes and time, reused for 24
hours; if a later check fails, the last result is shown). Nothing else is stored there.

Copy buttons write to the clipboard only when clicked. **Copy details** and **Copy versions**
are cleaned for sharing (no secret, paths or process IDs); the Debug mode copies in Details
(**Copy status JSON**, **Copy activity log**) are raw, process IDs included, so review them first.
**Report issue** opens a prefilled GitHub
issue form in your browser, carrying the versions and details in the URL; you review and edit
them there, and nothing is submitted until you send the form.

## Local connection

The program only listens on this PC (`127.0.0.1`), checks that requests really come from
Spotify, and requires the secret created for your install. It is not designed to be exposed to
a network.

## Dependencies and installation

The program is Rust, built on the MemLeash library pinned to a fixed commit. It downloads
nothing while running; the update check above is the dashboard asking GitHub Releases.

Node.js is not needed, except that Node.js 22+ may be asked for once to restore limits recorded
by an old Node-based install. The source and installer are public. The installer does not ask
for administrator rights and does not disable operating-system security controls.

## Your control

Select **Disabled** in the dashboard to switch limiting off; see
[when limits apply](docs/SERVER.md#when-limits-apply). The package includes an uninstaller and a
recovery procedure.

A forced stop or system crash can interrupt cleanup, so limits are recorded before they take
effect and recovery is attempted on the next launch.
