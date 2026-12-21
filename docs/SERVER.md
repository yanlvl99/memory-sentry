# How Memory Sentry limits Spotify

Português (Brasil): [SERVER.pt-BR.md](SERVER.pt-BR.md)

A small per-user program does the Windows memory work; the dashboard inside Spotify is only the
controls. For installation steps, see [INSTALLATION.md](INSTALLATION.md).

Finding Spotify's processes, reading their memory and applying limits come from the MemLeash
library, pinned to a fixed commit in `server/Cargo.toml`. The rules below, the local connection
to the dashboard and the saved settings are Memory Sentry's own.

## When limits apply

- At least one background state always stays selected: minimized, hidden in the tray, or
  visible but out of focus. A fresh install selects minimized and tray; out of focus is
  opt-in. Existing settings keep their choices.
- After the background delay in a selected state, each Spotify process has its memory released
  once, then a limit is set for it. This happens even when the PC has plenty of free memory.
  When free memory runs low, the lower scarce limits in the table are used.
- While Spotify is in front of you, limits are released and none are applied. The same happens
  when the window state is unknown, when you select **Disabled**, and at startup for anything a
  previous run left behind.
- A process playing audio gets the audio limit — 46 MB, or 36 MB when memory is scarce —
  whatever its type. No automatic limit passes 46 MB.
- Your own limits are 4–256 MB, per process type or per process tag (such as `#7` or
  `network`). A tag limit wins over the type limit, and either wins over the automatic values.
  They only set the value used in a selected background state. Clearing a tag limit falls back
  to the type limit, or to the automatic value when there is none.
- **Release memory now** in a process menu releases that process's memory once. It sets no
  limit and needs no background state.

Automatic limits:

| Process type | Normal | Memory scarce |
| --- | ---: | ---: |
| Main, Renderer | 32 MB | 8 MB |
| GPU | 16 MB | 8 MB |
| Utility | 12 MB | 4 MB |
| Helper | 8 MB | 4 MB |
| Crashpad | 4 MB | 4 MB |
| Audio | 46 MB | 36 MB |

Helper and Crashpad are Spotify's small background processes; you will see those names in the
dashboard's process list.

## Safety

- Before changing or releasing a limit, the program checks that the process is still the same
  one it recorded, so a reused process ID is never touched.
- Every limit is written to a recovery file before it is applied. Releasing returns the process
  to the Windows defaults. A failed release keeps its recovery record, is retried, and can
  block upgrade or uninstall rather than leaving a limit behind.
- If Spotify's processes cannot be listed completely, no new limits are applied until a clean
  listing succeeds, and existing limits are not released on a guess.
- The dashboard connection only listens on this PC (`127.0.0.1`), requires the secret created
  for your install, and checks that requests really come from Spotify.
- The dashboard never downloads or runs the program by itself; it only talks to it locally.
  Its update screen links the installer matching your PC for you to run.
- Setup is per-user: no administrator rights, and no Windows security tools are disabled.
- Logs stay in `%LOCALAPPDATA%\MemorySentryForSpicetify\logs`, which uninstall leaves in place.

Selecting **Disabled** stops new limits and keeps retrying any release that has not finished.

## Installer and signing

The installer is a per-user WiX v5 MSI. Updates replace the previous version, Repair restores
the shipped files, and neither needs administrator rights.

The current release is unsigned and may show SmartScreen or antivirus warnings. Verify the
download source instead of disabling security tools.

## Status

The project is still in testing. Reports from people running it on real Windows desktops are
what will get it to a stable release: playback continuity, coming back to the foreground,
startup recovery, upgrade and uninstall on Windows 10 and 11 with Spotify and Spicetify
installed. Reports from ARM64 PCs are especially welcome.
