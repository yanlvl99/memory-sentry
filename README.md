<div align="center">

<img src="assets/logo.png" alt="Memory Sentry logo" width="96">

# Memory Sentry

![Status](https://img.shields.io/badge/status-release%20candidate-blue)

English · [Português (Brasil)](README.pt-BR.md)

</div>

Memory Sentry lowers Spotify Desktop's resident RAM while it runs in the background on Windows. The dashboard lives inside Spotify through Spicetify; a separate per-user Rust process does the Windows memory work.

The trade-off: Spotify may take longer to respond when you bring it back to the foreground. It is an independent community project, not an official Spotify or Spicetify product. It is still in testing (a release candidate, not stable yet), but it has been in daily use for a while. Feedback from real-world use is welcome.

<div align="center">

![Memory Sentry dashboard inside Spotify, next to Windows Task Manager showing the Spotify process group at 67.7 MB.](assets/readme-banner.png)

*One session, not a controlled before-and-after benchmark.*

</div>

## Requirements

- Windows 10 or 11 desktop, x64.
- Spotify Desktop and [Spicetify CLI](https://spicetify.app/) for the same Windows user.

An ARM64 installer is also published, but it has not been tested on real ARM64 hardware and is not supported; use it at your own risk. If you try it, please [open an issue](https://github.com/yanlvl99/memory-sentry/issues) saying whether it worked or what error you hit — that feedback is the only way it gets tested.

## Installation

1. Download the `x64` MSI from [GitHub Releases](https://github.com/yanlvl99/memory-sentry/releases).
2. Run the MSI as the same user that runs Spotify and Spicetify. **Do not run it as Administrator.**
3. When Spotify reloads, open **Memory Sentry** from its sidebar.

The per-user MSI from GitHub Releases is the only supported installation. Installers are unsigned and may trigger SmartScreen warnings. Do not disable Windows security tools to get past a warning.

Upgrade and uninstall: [Installation Guide](docs/INSTALLATION.md).

## Using it

- **Enabled** applies limits in the background; **Disabled** stops new limits and releases the ones already applied.
- **Optimize when** picks the window states that trigger limiting: minimized, hidden in the tray, or visible but out of focus. At least one stays selected; a fresh install selects minimized and tray, with out of focus opt-in. Limiting starts after a background delay.
- Manual limits (4–256 MB) can be set per role or per process tag; they only set the cap value when a selected trigger applies, never in the foreground. Automatic caps never pass 46 MB.

The full rules for when limits apply: [episode policy](docs/SERVER.md#current-behavior).

## How it works

Spotify runs several processes (audio, rendering, GPU, utilities). Memory Sentry finds that tree, classifies each process by role, and caps its **working set** — the memory resident in physical RAM — through [`SetProcessWorkingSetSizeEx`](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-setprocessworkingsetsizeex).

A lower working set is not memory freed: commit size does not drop, and pages may fault back in when Spotify resumes, which is where the foreground delay comes from. It manages only Spotify's tree and promises no fixed saving.

## Privacy and security

Everything runs locally: no telemetry, analytics, crash reporting or remote logging. The one automatic outside request is the dashboard checking GitHub Releases for a newer version when it opens; that can be turned off in Settings, and nothing downloads or installs by itself. The server API binds to `127.0.0.1` and requires a per-install token.

Details: [PRIVACY.md](PRIVACY.md) and [SECURITY.md](SECURITY.md). Suggestions and bug reports are welcome in [GitHub issues](https://github.com/yanlvl99/memory-sentry/issues) — the dashboard can copy the versions, or open the issue form prefilled with them and the redacted diagnostic for you to review before submitting. Vulnerabilities go through [private reporting](https://github.com/yanlvl99/memory-sentry/security/advisories/new).

## Documentation

[Installation](docs/INSTALLATION.md) · [Server](docs/SERVER.md) · [Frontend](docs/FRONTEND.md) · [Troubleshooting](docs/TROUBLESHOOTING.md) · [Benchmarking](docs/BENCHMARKING.md) · [Development](docs/DEVELOPMENT.md) · [Privacy](PRIVACY.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

## License

[MPL-2.0](LICENSE). Releases published before this change remain under the license they shipped with.
