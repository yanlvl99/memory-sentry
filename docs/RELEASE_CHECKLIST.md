# Release checklist

Do not call the release stable until all required real-desktop tests are complete.

## Build and package

- [ ] `cargo test --manifest-path server/Cargo.toml --workspace --locked` passes (the workspace switch also runs the Core, Spotify and Windows crate suites).
- [ ] Windows x64 and ARM64 builds succeed (x86_64-pc-windows-msvc and aarch64-pc-windows-msvc).
- [ ] The WiX toolset builds the per-user MSI in CI.
- [ ] Only the official MSI and its SHA-256 checksum are uploaded and independently verified.
- [ ] Setup version and the version stated in README agree; the changelog accurately describes the unreleased changes.
- [ ] Root README is valid and points at the GitHub Releases MSI as the only installation method.
- [ ] No Node.js requirement remains for new server installations. Any remaining Node dependency is clearly documented as legacy recovery only.

## Required Windows 10 and Windows 11 desktop validation

- [ ] Install on a clean user account with Spotify Desktop and Spicetify already installed.
- [ ] Verify setup rejects unsupported OS editions before modifying files.
- [ ] Confirm setup is per-user, does not ask for admin and does not alter antivirus/SmartScreen/firewall settings.
- [ ] Confirm the recovery record is durably saved before each initial cap.
- [ ] Confirm the [episode policy](SERVER.md#current-behavior) end to end, including restore on shutdown, restart recovery and uninstall; pending restores remain recorded and are retried.
- [ ] Confirm an unresponsive recovery path leaves backups and blocks file removal.
- [ ] Test legacy Node migration with and without Node.js 22+ and with successful and failed recovery.
- [ ] Run at least five restore-to-interaction samples on representative low-, mid-, and higher-spec supported PCs; compare medians and record playback continuity, working-set reduction while minimized, UI reload/state retention, any temporary black screen on restore, and time until keyboard/mouse input is accepted.
- [ ] Verify the five-second confirmation countdown for manual role/tag limits below the role's automatic floor (the dashboard default for that role), that a tag limit wins over the role limit, and that clearing it falls back to the role limit.
- [ ] Verify manual trim (this process and all of role) frees resident pages without applying a cap and without a selected trigger.
- [ ] Verify the update check: prerelease installs see prereleases, stable installs do not, Later dismisses that version, turning the automatic check off stops the request, and Download MSI matches the machine architecture (release-page fallback when the asset is missing).
- [ ] Verify English/Portuguese UI language selection.
- [ ] Verify no network telemetry is emitted by the server.
- [ ] Verify uninstall removes only the Memory Sentry program files and Custom App, leaving the data folder (settings and logs under `%LOCALAPPDATA%\MemorySentryForSpicetify`) intact.

## Public release

- [ ] Promote `develop` to `main` through a release pull request, then create the version tag on the `main` merge commit; the publish workflow builds and attaches the installers from that tag.
- [ ] CI passes on the exact release commit.
- [ ] MSI and SHA-256 files are attached to the correct release.
- [ ] Mark any release candidate (a `-rc.N` or `0.x` version) as a prerelease; set it as `latest` and create a stable release only after every required Windows 10/11 real-desktop test passes.
- [ ] Never state the release has no antivirus warnings; the current executable is unsigned.
