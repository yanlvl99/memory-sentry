# Release checklist

Do not call the release stable until all required desktop tests are complete.

## Build and package

- [ ] The validation commands in [DEVELOPMENT.md](DEVELOPMENT.md#validate) pass.
- [ ] Windows x64 and ARM64 builds succeed (`x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`).
- [ ] The WiX toolset builds the per-user MSI in CI.
- [ ] Only the official MSIs (x64 and ARM64) are uploaded.
- [ ] MSI file names and the server `--version` agree with `server/Cargo.toml` (the MSI
      ProductVersion is its numeric prefix, without any prerelease suffix).
- [ ] The changelog accurately describes the unreleased changes.
- [ ] Status wording matches reality everywhere it appears (README badge and intro, release
      notes intro): release candidate while in testing, no stronger or weaker claim.
- [ ] The README points at the GitHub Releases MSI as the only installation method.
- [ ] No Node.js requirement remains for new installs. Any remaining Node dependency is
      documented as legacy recovery only.

## Required Windows 10 and Windows 11 desktop validation

- [ ] Install on a clean user account with Spotify Desktop and Spicetify already installed.
- [ ] On an unsupported OS edition (e.g. Windows Server) and with the wrong-architecture
      MSI, setup fails with a clear message naming the problem (and, for architecture, the
      matching installer to download) instead of half-configuring.
- [ ] Setup is per-user, does not ask for admin, and does not alter antivirus, SmartScreen or
      firewall settings.
- [ ] The recovery record is durably saved before each initial limit.
- [ ] [When limits apply](SERVER.md#when-limits-apply) holds end to end, including release on
      shutdown, restart recovery and uninstall. Pending releases stay recorded and are retried.
- [ ] An unresponsive recovery path leaves backups in place and blocks file removal.
- [ ] Legacy Node migration works with and without Node.js 22+, and with successful and failed
      recovery.
- [ ] At least five restore-to-interaction samples on representative low-, mid- and higher-spec
      PCs. Compare medians; record playback continuity, memory in use while minimized, UI
      reload/state retention, any temporary black screen, and time until input is accepted.
- [ ] The five-second confirmation countdown for manual limits below the highest automatic
      value in scope; a tag limit wins over the role limit, and clearing it falls back.
- [ ] Manual release-memory (this process and all of a type) releases memory without applying a
      limit and without a selected trigger.
- [ ] Update check: prerelease installs see prereleases, stable installs do not; Later dismisses
      that build; turning the automatic check off stops the request; Download installer matches
      the machine architecture, with the release page as fallback.
- [ ] English and Portuguese UI language selection.
- [ ] The server sends no usage data anywhere.
- [ ] Programs and Features / Settings → Apps shows the colored product icon and repository
      link. Install/uninstall progress text names the two long steps in plain words. The branded
      dialog/banner bitmaps render without covering wizard text. Cancel is hidden while the
      deferred steps run.
- [ ] Uninstall removes only the Memory Sentry program files and Custom App, and erases the
      install secret and the settings copies that can hold it (`settings.json.bad`,
      `settings.json.tmp`, `settings.previous`, including the legacy folder copy; an unreadable
      settings file is deleted instead of kept). Readable settings and logs stay under
      `%LOCALAPPDATA%\MemorySentryForSpicetify` for a reinstall, which creates a fresh secret.

## Public release

- [ ] Bump `version` in `server/Cargo.toml` to the release version, and move the
      `CHANGELOG.md` Unreleased bullets under a new `## <version>` heading (one `- ` bullet
      per line; the release-notes builder rejects anything else), leaving a fresh empty
      Unreleased section.
- [ ] Cut the release from the `main` commit being released: create the version tag (`v*`)
      on it, or push a commit starting with `chore(release): publish v`. The publish
      workflow builds and attaches the installers.
- [ ] CI passes on the exact release commit.
- [ ] MSI files are attached to the correct release.
- [ ] The release body is the version's `CHANGELOG.md` section under "What's changed", with
      every merged pull request since the previous tag folded into the "Pull requests" details
      block and the build-commit marker after it. `scripts/release-notes.mjs` builds it from
      `GITHUB_SHA`; a local preview with `node scripts/release-notes.mjs <version>` carries no
      marker.
- [ ] Mark any release candidate (a `-rc.N` or `0.x` version) as a prerelease. Set it as
      `latest`, and create a stable release, only after every required Windows 10/11 desktop
      test passes.
- [ ] Never state the release has no antivirus warnings; the current executable is unsigned.
