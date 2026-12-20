# Release checklist

Do not call the release stable until all required desktop tests are complete.

## Build and package

- [ ] The validation commands in [DEVELOPMENT.md](DEVELOPMENT.md#validate) pass.
- [ ] Windows x64 and ARM64 builds succeed (x86_64-pc-windows-msvc and aarch64-pc-windows-msvc).
- [ ] The WiX toolset builds the per-user MSI in CI.
- [ ] Only the official MSIs (x64 and ARM64) are uploaded.
- [ ] The MSI file names and the server `--version` agree with the version in `server/Cargo.toml` (the MSI ProductVersion is its numeric prefix, without any prerelease suffix); the changelog accurately describes the unreleased changes.
- [ ] Root README is valid and points at the GitHub Releases MSI as the only installation method.
- [ ] No Node.js requirement remains for new server installations. Any remaining Node dependency is clearly documented as legacy recovery only.

## Required Windows 10 and Windows 11 desktop validation

- [ ] Install on a clean user account with Spotify Desktop and Spicetify already installed.
- [ ] Verify setup rejects unsupported OS editions before modifying files.
- [ ] Confirm setup is per-user, does not ask for admin and does not alter antivirus/SmartScreen/firewall settings.
- [ ] Confirm the recovery record is durably saved before each initial cap.
- [ ] Confirm the [when limits apply](SERVER.md#when-limits-apply) end to end, including restore on shutdown, restart recovery and uninstall; pending restores remain recorded and are retried.
- [ ] Confirm an unresponsive recovery path leaves backups and blocks file removal.
- [ ] Test legacy Node migration with and without Node.js 22+ and with successful and failed recovery.
- [ ] Run at least five restore-to-interaction samples on representative low-, mid-, and higher-spec supported PCs; compare medians and record playback continuity, working-set reduction while minimized, UI reload/state retention, any temporary black screen on restore, and time until keyboard/mouse input is accepted.
- [ ] Verify the five-second confirmation countdown for manual role/tag limits below the highest automatic floor among the scope's processes (the dashboard default for that scope), that a tag limit wins over the role limit, and that clearing it falls back to the role limit.
- [ ] Verify manual trim (this process and all of role) trims resident pages without applying a cap and without a selected trigger.
- [ ] Verify the update check: prerelease installs see prereleases, stable installs do not, Later dismisses that version, turning the automatic check off stops the request, and Download MSI matches the machine architecture (release-page fallback when the asset is missing).
- [ ] Verify English/Portuguese UI language selection.
- [ ] Verify no network telemetry is emitted by the server.
- [ ] Verify Programs and Features / Settings > Apps shows the colored product icon and the repository link, that install/uninstall progress text names the two long steps (installing the plugin via `spicetify apply`, releasing limits on uninstall), that the branded dialog/banner bitmaps render without covering wizard text, and that Cancel is hidden while the deferred steps run.
- [ ] Verify uninstall removes only the Memory Sentry program files and Custom App, erases the access token and the settings copies that can hold it (`settings.json.bad`, `settings.json.tmp`, `settings.previous`, including the legacy folder copy; an unparseable settings file is deleted instead of kept), and leaves parseable settings and logs under `%LOCALAPPDATA%\MemorySentryForSpicetify` for a reinstall, which generates a fresh token.

## Public release

- [ ] Promote `develop` to `main` through a release pull request, then create the version tag on the `main` merge commit; the publish workflow builds and attaches the installers from that tag.
- [ ] CI passes on the exact release commit.
- [ ] MSI files are attached to the correct release.
- [ ] The release body is the version's `CHANGELOG.md` section under "What's changed", with every merged pull request since the previous tag folded into the "Pull requests" details block and the build-commit marker after it (`scripts/release-notes.mjs` builds it from `GITHUB_SHA`; a local preview with `node scripts/release-notes.mjs <version>` carries no marker).
- [ ] Mark any release candidate (a `-rc.N` or `0.x` version) as a prerelease; set it as `latest` and create a stable release only after every required Windows 10/11 desktop test passes.
- [ ] Never state the release has no antivirus warnings; the current executable is unsigned.
