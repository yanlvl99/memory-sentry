# Installation guide

Português (Brasil): [INSTALLATION.pt-BR.md](INSTALLATION.pt-BR.md)

**Supported: Windows 10 and Windows 11 desktop editions, x64 or ARM64.**

Not sure which your PC is? Settings → System → About shows the system type
("64-bit operating system, x64-based processor" or "ARM-based processor").

You also need [Spotify Desktop](https://open.spotify.com/download) and
[Spicetify CLI](https://spicetify.app/), installed for the same Windows user. The controls are a
Spicetify Custom App inside Spotify; a separate small program does the memory work.

## Install

1. Open the [releases page](https://github.com/yanlvl99/memory-sentry/releases).
2. Download the installer matching your PC (`-x64.msi` or `-arm64.msi`) attached to the
   release.
3. Run it as the same Windows user that runs Spotify and Spicetify. Do not run as
   Administrator.
4. You do not have to close Spotify. The installer stops any running Memory Sentry first.
5. Wait for the setup step to finish. It registers Memory Sentry with Spicetify and runs
   `spicetify apply`, which patches Spotify, checks for its own update and may restart Spotify.
   This is the slow part, even though the files are small. The progress dialog names the step
   and hides Cancel while it runs, because it cannot be interrupted safely. What happened is
   recorded in `logs\setup.log`.
6. When Spotify returns, open **Memory Sentry** in its sidebar. It is also set to start when
   you log in.

Those MSIs are the only supported installation. The source archives GitHub generates are for
reading the code, not for installing.

## Upgrade

Run the newer MSI the same way. The running program is stopped, and when the new one starts it
first releases any limits the old one had recorded.

Upgrading from the old Node.js preview: if that version left a `working-set-backup.json`
behind, the installer stops only that old program and tries its restore command. It may ask for
Node.js 22+ once, just for that. Never delete a recovery backup by hand to force an upgrade.

## Repair

Run the same MSI again and choose Repair. It restores the shipped files and reruns setup;
your settings stay.

## Uninstall

Use Windows Settings → Apps → Installed apps → Memory Sentry → Uninstall.

Before removing files, Memory Sentry releases the limits it applied (Spotify goes back to the
Windows defaults), removes its start-at-login entry and deregisters from Spicetify. Spotify may
refresh or restart during this; you do not need to close it yourself.

If releasing the limits fails, uninstall stops and keeps the program and its recovery data, so
nothing is left limited with no way back.

Logs and settings stay in `%LOCALAPPDATA%\MemorySentryForSpicetify` after uninstall, so a
reinstall keeps your configuration. The secret created for your install is erased, along with
the settings copies that can hold it; a settings file that cannot be read is deleted instead of
kept. A reinstall creates a new secret.

## Security and unsupported systems

The installer is per-user and should not ask for administrator rights. It does not disable
antivirus, SmartScreen, the firewall or other Windows security controls.

The installer is unsigned, so Windows may show a reputation warning. Check that the download
came from the official releases page instead of bypassing warnings blindly.

Not supported: Windows Server, Windows 7/8/8.1, macOS and Linux.
