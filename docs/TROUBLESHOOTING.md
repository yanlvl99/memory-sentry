# Troubleshooting

Português (Brasil): [TROUBLESHOOTING.pt-BR.md](TROUBLESHOOTING.pt-BR.md)

Memory Sentry supports Windows 10 and Windows 11 desktop editions, x64 or ARM64.

## The dashboard says Memory Sentry isn't running

Follow the steps on that screen first. If it instead says the versions do not match, the
dashboard and the memory program came from different releases — run the latest MSI so both are
installed together.

The only supported installation is the MSI from
[GitHub Releases](https://github.com/yanlvl99/memory-sentry/releases). There is no portable or
separate build.

To see why it did not start, open PowerShell and run:

```powershell
& "$env:LOCALAPPDATA\Programs\MemorySentryForSpicetify\MemorySentry.exe" --launch
Get-Content "$env:LOCALAPPDATA\MemorySentryForSpicetify\logs\startup.log" -Tail 40
```

The first command prints the error if it cannot start; the second shows the startup log, if one
was created.

- If `MemorySentry.exe` itself is missing, run the MSI again and choose Repair.
- For events after startup, look at `helper.log` in the same `logs` folder.
- "Could not bind local API on 127.0.0.1:38472" means another program is already
  listening on that port.
- "Invalid local token" means the dashboard and the program were set up with different
  secrets. Run the MSI again to set both up together.

Logs stay on your PC; they are not uploaded.

## Uninstalling while Spotify is open

That is fine — you do not need to close Spotify first.

Uninstall releases the limits, removes the start-at-login entry, deregisters from Spicetify and
runs `spicetify apply`, which may refresh Spotify. If the limits cannot be confirmed released,
uninstall stops and keeps the recovery files instead of deleting them.

## Two Memory Sentry entries in Programs and Features

A current install is a single per-user entry. A second, fixed `1.0.0.0` entry is a leftover
from a pre-release build installed before the per-user MSI existed, in a machine-wide place the
current installer cannot reach. It points at a product that is no longer registered, so the row
does nothing. Leaving it is harmless; the only `MemorySentry.exe` should be under
`%LOCALAPPDATA%\Programs\MemorySentryForSpicetify`.

To remove the dead row (optional, and only on machines that had that old build), run PowerShell
as administrator:

```powershell
reg.exe delete "HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall\{11504C42-5CF2-4B7F-B357-1562AFBD1561}" /f
```

## Spotify restarts during setup

That is expected. Setup does not need Spotify closed by hand; `spicetify apply` may restart it
itself.

## Setup says Spicetify was not found

Memory Sentry never downloads Spicetify for you. Install
[Spicetify CLI](https://spicetify.app/) for the same Windows user that runs Spotify, then run
Setup again.

## Spotify is slow to respond after coming back

Some delay is the trade-off: pages that were pushed out of RAM come back when Spotify resumes.

On weaker PCs the window can briefly appear black while the interface returns. **That alone
does not mean Spotify reloaded or lost your place** — check whether the page and state came
back as they were. Input may take a few seconds.

A persistent black screen, lost state, a crash, interrupted playback or a very long delay is
not normal. Turn Memory Sentry **Disabled** to stop all limits, and if it persists, report it
with your logs and roughly how long restore-to-input took.

The **Time to release limits** figure in Details measures only releasing the limits, not when
Spotify accepts input again.

## Memory in use dropped, but commit size did not

That is expected. Memory Sentry limits the memory each Spotify process keeps in RAM (its
working set). It does not release Spotify's committed memory, so Task Manager's **Commit size**
column can stay the same while **Memory** drops.

Pages pushed out can stay cached in RAM and return quickly. If hard page faults, pagefile
activity or restore delay jump on a low-memory PC, the limits may be too aggressive for that
machine: turn Memory Sentry **Disabled** and include the measurements in a report.

## Uninstall stops because recovery failed

That is a deliberate safety stop, so limits are not left applied with no record of them. Retry
after reading the error. If the program is missing but recovery records remain, reinstall the
same release so it can read them and restore.

Do not delete `working-set-backup.tsv`, `working-set-backup.previous` or the legacy
`working-set-backup.json` by hand.

## SmartScreen or antivirus warning

A new unsigned program can trigger a warning even when its source is open. Verify the download
came from the official repository. Never disable Defender or SmartScreen to install.

If you think it is a false positive, open a normal issue with the antivirus name, the exact
detection name and your Memory Sentry version (see [SECURITY.md](../SECURITY.md)).

## Logs

Logs are written under `%LOCALAPPDATA%\MemorySentryForSpicetify\logs` and remain after
uninstall. They are not uploaded. Check them for personal file paths before attaching them to a
public issue.
