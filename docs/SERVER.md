# Memory Sentry server

The server is the per-user Rust process that does the Windows memory work for the Spicetify Custom App: process discovery and classification, working-set limits, the loopback dashboard API, per-install authentication, recovery persistence, per-user startup, and guarded upgrade/uninstall commands. For installation steps, see [INSTALLATION.md](INSTALLATION.md).

Process discovery, classification, command lines, memory counters and the working-set operations come from the MemLeash library, pinned by commit in `server/Cargo.toml`. What stays local is the policy, the API and persistence. Window-state classification is MemLeash's, over the principal process's windows; the installer's process enumeration is MemLeash's `find_by_name`, narrowed by its `image_path` match and stopped through its identity-revalidated `terminate`, fail-closed when a same-name process cannot be read.

## Current behavior

- At least one trigger always stays selected (minimized, visible but unfocused, or hidden in the
  tray). Fresh settings select minimized and tray; visible but unfocused is opt-in. Existing
  settings keep their saved trigger choices. After the configured background delay in a selected
  trigger state, each process in Spotify's tree is trimmed once per background episode and capped at its role floor, even when
  memory is plentiful; scarce memory uses the lower floor, housekeeping roles first.
- Only the foreground, an unknown window state, or a state whose trigger is not selected stays
  uncapped. Returning to the foreground, an unknown window state, or disabling releases
  everything, and startup releases whatever a previous run left.
- A process with an active audio session caps at the audio floor (46 MB, or 36 MB under scarcity)
  whatever its role label; no automatic cap passes 46 MB. The status payload reports that same
  value as the process's `defaultCapMB`: while an episode runs it follows the episode's locked
  pressure level (scarcity only escalates within an episode, never relaxes), and with no episode
  running it previews the current pressure. `pressureLevel` stays the instantaneous reading.
- A manual limit is 4-256 MB, per role or per tag (the process sub-label, such as `#7` or
  `network`). A tag limit wins over the role limit, and a manual limit wins over the role, audio
  and scarcity floors; either only sets the cap value when a selected trigger applies. Clearing a
  tag limit falls back to the role limit, or to the automatic floor when there is none.
- A user-requested trim from the process menu trims resident pages only: it applies no cap and
  needs no trigger.
- Automatic floors are Main/GPU 32 MB, Renderer 43 MB, Utility `network` 16 MB, other
  Utility/Helper 8 MB, Crashpad 4 MB and Audio 46 MB. Under scarcity they drop to Main/GPU/Renderer
  8 MB, Utility/Helper/Crashpad 4 MB and Audio 36 MB. These are provisional starting points, not
  measured values.
- A cap trims first, then pins floor and ceiling at the same value — trimming after pinning would
  empty the working set past the hard floor. If pinning fails with a Win32 error, the server falls
  back to a ceiling-only cap at the same value and logs it as such.
- The status payload reports the build commit as `helper.commit`, embedded from CI
  (`GITHUB_SHA`) at build time; a local build reports it empty. The dashboard uses it to tell
  two builds of the same version apart.

## Safety model

1. Each working-set change verifies the target process creation timestamp before modifying or releasing limits, so a reused PID is never touched.
2. A recovery record carrying the new value is durable before a limit is applied. Releasing returns the process to the Windows default soft limits; no original limits are read or restored. A failed action is retried by the monitor; a queued trim or cap only runs while its trigger still holds.
3. A failed release retains its recovery record and can block upgrade or uninstall.
4. Discovery is fail-closed: a partial scan (a skipped process, unavailable audio sessions, or every command line unreadable) is a discovery error that blocks applying limits until a complete pass lands, and existing limits are not released on a bad snapshot.
5. The server API binds only to `127.0.0.1`, requires a per-install token, and checks the Host header and the Spotify HTTPS Origin.
6. The Custom App does not download or execute the server; it only talks to the local API.
7. Setup is per-user and does not request elevation or disable Windows security tools.
8. Logs remain local in the data folder (`%LOCALAPPDATA%\MemorySentryForSpicetify\logs`), which the uninstaller leaves in place.

Selecting **Disabled** in the dashboard stops new limits and retries pending releases while disabled.

## Installer

The installer is a per-user WiX v5 MSI. MajorUpgrade handles updates, native Repair restores the shipped files, and Windows Installer custom actions stop the previous server and integrate with Spicetify, all without administrator privileges.

## Signing

The current release is unsigned and may show SmartScreen or antivirus reputation warnings. Verify the download source instead of disabling security tools.

## Status

The project is still in testing, and reports from people running it on real Windows desktops are what will get it to a stable release. Unit tests, cross-compilation and CI packaging do not replace desktop validation: playback continuity, foreground restoration, startup recovery, upgrade and uninstall behavior on Windows 10 and 11 desktops with Spotify and Spicetify installed still need to be measured before a release is called stable.
