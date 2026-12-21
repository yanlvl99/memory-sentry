<div align="center">

<img src="assets/logo.png" alt="Memory Sentry logo" width="96">

# Memory Sentry

![Status](https://img.shields.io/badge/status-release%20candidate-blue)
[![CI](https://github.com/yanlvl99/memory-sentry/actions/workflows/validate.yml/badge.svg?branch=main)](https://github.com/yanlvl99/memory-sentry/actions/workflows/validate.yml)
[![Latest release](https://img.shields.io/github/v/release/yanlvl99/memory-sentry?include_prereleases&display_name=tag)](https://github.com/yanlvl99/memory-sentry/releases)

English · [Português (Brasil)](README.pt-BR.md)

</div>

Memory Sentry lowers how much RAM Spotify Desktop keeps in use while it runs in the background
on Windows. The controls live inside Spotify, through Spicetify; a separate small program does
the memory work.

The trade-off: Spotify may take a moment longer to respond when you bring it back.

It is an independent community project, not an official Spotify or Spicetify product. It is
still in testing (a release candidate, not stable yet), but the x64 build has been in daily
use for a while. Feedback from real-world use is welcome.

<div align="center">

![Memory Sentry dashboard inside Spotify, next to Windows Task Manager showing the Spotify process group at 67.7 MB.](assets/readme-banner.png)

*One session, not a controlled before-and-after benchmark.*

</div>

## Requirements

- Windows 10 or 11 desktop, x64 or ARM64.
- Spotify Desktop and [Spicetify CLI](https://spicetify.app/) for the same Windows user.

On an ARM64 PC, feedback from real hardware is especially welcome: a short
[issue](https://github.com/yanlvl99/memory-sentry/issues) saying whether it worked helps.

## Installation

1. Download the MSI matching your PC (`x64` or `arm64`) from
   [GitHub Releases](https://github.com/yanlvl99/memory-sentry/releases).
2. Run it as the same user that runs Spotify and Spicetify. **Do not run it as Administrator.**
3. When Spotify reloads, open **Memory Sentry** from its sidebar.

Those MSIs are the only supported installation. Installers are unsigned and may trigger
SmartScreen warnings; do not disable Windows security tools to get past a warning.

Upgrade and uninstall: [Installation Guide](docs/INSTALLATION.md).

## Using it

- **Enabled** limits Spotify's memory in the background. **Disabled** stops new limits and
  releases the ones already applied.
- **Optimize when** picks when limiting starts: minimized, hidden in the tray, or visible but
  out of focus. At least one stays selected; a fresh install selects minimized and tray.
  Limiting starts after a short background delay.
- You can set your own limits (4–256 MB) per process type or per process tag. They only apply
  in the background states you selected, never while Spotify is in front of you. Automatic
  limits never pass 46 MB.

The full rules: [when limits apply](docs/SERVER.md#when-limits-apply).

## How it works

Spotify runs several processes (audio, rendering, GPU, utilities). Memory Sentry finds them,
sorts each by type, and limits the memory each one keeps in RAM — its **working set** — through
[`SetProcessWorkingSetSizeEx`](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-setprocessworkingsetsizeex).

A smaller working set is not memory freed for good. Spotify's committed memory does not drop,
and pages can come back when it resumes, which is where the short delay comes from.

Memory Sentry only touches Spotify's processes, and it promises no fixed saving.

## Privacy and security

Everything runs on your PC. No usage data, analytics, crash reports or remote logs are sent
anywhere.

The one automatic outside request is checking GitHub Releases for a newer version when the
dashboard opens; the result is reused for 24 hours. That can be turned off in Settings, and
nothing downloads or installs by itself.

The dashboard talks to the memory program only on this PC (`127.0.0.1`), with a secret created
for your install.

Details: [PRIVACY.md](PRIVACY.md) and [SECURITY.md](SECURITY.md).

Suggestions and bug reports are welcome in
[GitHub issues](https://github.com/yanlvl99/memory-sentry/issues). The dashboard can copy the
versions and details for you to review before submitting. Vulnerabilities go through
[private reporting](https://github.com/yanlvl99/memory-sentry/security/advisories/new).

## Documentation

For users: [Installation](docs/INSTALLATION.md) · [When limits apply](docs/SERVER.md) ·
[Troubleshooting](docs/TROUBLESHOOTING.md) · [Privacy](PRIVACY.md) · [Security](SECURITY.md) ·
[Changelog](CHANGELOG.md)

For contributors: [Contributing](CONTRIBUTING.md) · [Development](docs/DEVELOPMENT.md) · [Frontend](docs/FRONTEND.md) ·
[Benchmarking](docs/BENCHMARKING.md) · [Release checklist](docs/RELEASE_CHECKLIST.md)

## License

[MPL-2.0](LICENSE). Releases published before this change remain under the license they shipped
with. Third-party crate notices are in
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt), shipped in the installer's docs folder.
