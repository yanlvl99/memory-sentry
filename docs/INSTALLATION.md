# Installation guide

**Supported systems: Windows 10 and Windows 11 desktop editions, x64.** An ARM64 installer is published, but it has not been tested on real ARM64 hardware and ARM64 is not a supported configuration; use it at your own risk. If you try it, please [open an issue](https://github.com/yanlvl99/memory-sentry/issues) saying whether it worked or what error you hit.

**Spicetify is required by the current release.** [Spotify Desktop](https://open.spotify.com/download) and [Spicetify CLI](https://spicetify.app/) must be installed for the same Windows user. The plugin is a Spicetify Custom App; the separate Memory Sentry server performs Windows process-memory management.

## The only supported installation method

1. Open the official release page: https://github.com/yanlvl99/memory-sentry/releases
2. Download the **Memory Sentry** `-x64.msi` installer attached to that release. (The `-arm64.msi` is published untested on real hardware; see the supported-systems note above.)
3. Run the installer as the same Windows user that runs Spotify and Spicetify. Do not run as Administrator.
4. The installer stops any running Memory Sentry server silently before replacing installed files. You do not have to close Spotify manually.
5. The installer lays down the server and Custom App, then checks the supported Windows edition, migrates an existing install's data, writes its local settings, detects and registers with Spicetify, starts and health-checks the local API, and applies the plugin through `spicetify apply` (or `spicetify backup apply` when Spicetify itself reports no backup). That apply step is the slow part: Spicetify patches Spotify, checks for its own update and may restart Spotify, so the status dialog can sit on it for a while even though the files themselves are small. The progress dialog names this step and hides Cancel while it runs, because that step cannot be interrupted safely; each Spicetify command, how long it took and the final configure outcome are kept in `logs\setup.log`.
6. When Spotify returns, select Memory Sentry in the sidebar. The server is also registered to start at login for the current user.

The only supported installation method is the official per-user MSI from GitHub Releases. GitHub-generated source archives are for code review, not installation.

## Upgrade from the Node.js preview

The official per-user MSI is also the supported upgrade route. On upgrade the running server is stopped; when the new one starts it releases any caps still recorded in the recovery file before applying new ones. If a previous Node-based version has an outstanding `working-set-backup.json`, the installer stops only the matching legacy server and attempts its restore command. It may require Node.js 22+ temporarily for that migration. Never delete a recovery backup manually to force an upgrade.

## Uninstall

Use Windows Settings → Apps → Installed apps → Memory Sentry → Uninstall. The pre-uninstall command releases the working-set caps it applied, returning Spotify to the Windows default limits, then removes the current-user startup entry and deregisters the plugin before the files are removed. Spotify does not need to be closed manually; `spicetify apply` may refresh/restart it. If recovery fails, uninstall stops and preserves program/recovery data.

Logs remain at `%LOCALAPPDATA%\MemorySentryForSpicetify` after uninstall, and so do parseable settings, so reinstalling keeps the current configuration. The internal access token is erased on uninstall, along with the settings copies that can hold it; a settings file that cannot be parsed is deleted instead of kept. A reinstall generates a new token.

## Security and unsupported systems

The installer is per-user and should not request administrator privileges. It does not disable antivirus, SmartScreen, the firewall or Windows security controls. Unsigned setup files may still show reputation warnings; verify the download source instead of blindly bypassing warnings.

Unsupported: Windows Server, Windows 7/8/8.1, macOS, and Linux. The `arm64` installer is published without support and has not been tested on real ARM64 hardware.
