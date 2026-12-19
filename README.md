# Memory Sentry

[![Release](https://img.shields.io/github/v/release/yanlvl99/memory-sentry?include_prereleases&sort=semver&label=release)](https://github.com/yanlvl99/memory-sentry/releases)
[![Validation](https://github.com/yanlvl99/memory-sentry/actions/workflows/validate.yml/badge.svg?branch=main)](https://github.com/yanlvl99/memory-sentry/actions/workflows/validate.yml)
[![License](https://img.shields.io/github/license/yanlvl99/memory-sentry?label=license)](LICENSE)
![Status](https://img.shields.io/badge/status-experimental-orange)

English · [Português (Brasil)](README.pt-BR.md)

Memory Sentry is designed to reduce Spotify Desktop's resident RAM usage while it runs in the background. The [episode policy](docs/SERVER.md#current-behavior) is described in the server guide.

The trade-off: Spotify may take longer to become responsive when you bring it back to the foreground.

The dashboard is integrated into Spotify through Spicetify. A separate, per-user Rust process handles the Windows memory operations. Memory Sentry is an independent community project, not an official Spotify or Spicetify product.

![Memory Sentry dashboard inside Spotify, showing per-process memory roles and manual limits, and the Spotify process group in Windows Task Manager.](assets/readme-banner.png)

*Dashboard snapshot from one session. This is not a controlled before-and-after benchmark.*

> **Experimental:** The current release is a release candidate, not a stable release. The full Windows desktop test matrix is still incomplete. Results and restore times vary by hardware, workload, and Windows configuration.

## What it does

- **Per-process limits:** Monitors Spotify's process tree instead of treating the application as one process.
- **Episode control:** See the [episode policy](docs/SERVER.md#current-behavior).
- **Background triggers:** Choose whether optimization runs when Spotify is behind another window, minimized, in the tray, or in any combination of those states.

## Requirements

- Windows 10 or Windows 11 desktop edition.
- x64 processor architecture. An ARM64 installer is also published, but it has not been tested on real ARM64 hardware and ARM64 is not a supported configuration; use it at your own risk.
- Spotify Desktop and [Spicetify CLI](https://spicetify.app/) installed for the same Windows user.

Windows Server, macOS, and Linux are not supported.

## Installation

1. Open the [GitHub Releases page](https://github.com/yanlvl99/memory-sentry/releases).
2. Download the **Memory Sentry** `x64` MSI together with its `.sha256` checksum. (The `arm64` MSI is published untested on real hardware; see Requirements.)
3. Verify the checksum before running the installer.
4. Run the MSI as the same Windows user that runs Spotify and Spicetify. **Do not run it as Administrator.**
5. Once setup finishes and Spotify reloads, open **Memory Sentry** from Spotify's sidebar.

See the [Installation Guide](docs/INSTALLATION.md) for detailed installation, upgrade, and uninstall instructions.

The official per-user MSI from GitHub Releases is the only supported installation method.

**Release warning:** Current installers are unsigned and may display Windows SmartScreen reputation warnings. A SHA-256 checksum confirms file integrity, not publisher identity. Do not disable Windows security tools or blindly bypass warnings.

## Using Memory Sentry

Open Memory Sentry from Spotify's sidebar.

The main memory mode has two states:

- **Enabled:** Runs the episode policy and allows manual cap values per role or per process tag.
- **Disabled:** Stops applying new limits and releases the caps already applied.

Under **Optimize when**, select the Spotify window states that should trigger optimization and choose the background delay.

## How it manages memory

Spotify runs multiple processes for different tasks, such as audio, rendering, GPU work, and utility services. Memory Sentry discovers this process tree and classifies its members by role.

When limits apply is the [episode policy](docs/SERVER.md#current-behavior).

On Windows, Memory Sentry applies per-process working-set limits through [`SetProcessWorkingSetSizeEx`](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-setprocessworkingsetsizeex).

### What working set means

A process's **working set** is the portion of its memory currently resident in physical RAM.

Changing a working-set limit does not decommit process memory or directly reduce its commit size. Pages may need to become resident again when Spotify resumes, which can increase page faults and delay interaction.

Memory Sentry only manages Spotify's process tree. It is not a system-wide RAM cleaner, and it does not promise a fixed amount or percentage of memory savings.

For a repeatable way to measure memory changes and restore responsiveness, see the [Benchmarking Guide](docs/BENCHMARKING.md).

### Recovery behavior

Before applying a limit, the server records the affected process so the cap can be released later, back to the Windows default soft limits.

If restoration cannot be confirmed, recovery data is retained for another attempt. Do not delete recovery files manually.

## Privacy and security

Memory Sentry is designed to run locally.

- No telemetry, analytics SDK, crash-reporting service, or remote logging.
- When the dashboard opens, it checks GitHub Releases for a newer version. That automatic check can be turned off in Settings > About, and nothing downloads or installs by itself.
- The server API binds to `127.0.0.1` and requires an internal per-install token.
- Settings, recovery data, and diagnostic logs stay on the PC.
- Process metadata is read to discover and monitor Spotify's process tree. Spotify account credentials, track names, playlists, and listening history are not read or stored.
- The installer runs per-user and does not require administrator privileges.

See [PRIVACY.md](PRIVACY.md) and [SECURITY.md](SECURITY.md) for more details. Contact is through [GitHub issues](https://github.com/yanlvl99/memory-sentry/issues); vulnerabilities go through [private reporting](https://github.com/yanlvl99/memory-sentry/security/advisories/new).

## Development

The project uses Rust for the Windows server and TypeScript for the Spicetify Custom App.

Requirements:
- Stable Rust toolchain.
- Node.js 22+ for the Custom App build.

The validation commands live in the [Development Guide](docs/DEVELOPMENT.md#validate).

CI also builds the Windows x64 and ARM64 packages. The ARM64 package has not been run on real ARM64 hardware. Automated checks do not replace testing the full application with Spotify on a Windows desktop.

See the [Development Guide](docs/DEVELOPMENT.md) for build, packaging, and testing details.

## Documentation

- [Installation Guide](docs/INSTALLATION.md)
- [Server Guide](docs/SERVER.md)
- [Frontend Guide](docs/FRONTEND.md)
- [Troubleshooting](docs/TROUBLESHOOTING.md)
- [Benchmarking Guide](docs/BENCHMARKING.md)
- [Development Guide](docs/DEVELOPMENT.md)
- [Privacy Policy](PRIVACY.md)
- [Security Policy](SECURITY.md)
- [Changelog](CHANGELOG.md)

## License

Memory Sentry is licensed under [MPL-2.0](LICENSE). Releases published before this change remain under the license they shipped with.