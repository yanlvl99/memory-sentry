<div align="center">

<img src="assets/logo.png" alt="Memory Sentry logo" width="96">

# Memory Sentry

![Status](https://img.shields.io/badge/status-release%20candidate-blue)
[![CI](https://github.com/yanlvl99/memory-sentry/actions/workflows/validate.yml/badge.svg?branch=main)](https://github.com/yanlvl99/memory-sentry/actions/workflows/validate.yml)
[![Latest release](https://img.shields.io/github/v/release/yanlvl99/memory-sentry?include_prereleases&display_name=tag)](https://github.com/yanlvl99/memory-sentry/releases)

English · [Português (Brasil)](README.pt-BR.md)

</div>

Leave Spotify open in the background and it still holds on to a good chunk of RAM, even when
you are not listening to anything. Memory Sentry makes it hold on to less while it sits in the
background on Windows, so that memory is there for whatever you are actually doing.

You control it from inside Spotify itself, through Spicetify (the tool that lets you customize
Spotify). A small separate program does the actual memory work.

Your music keeps playing without interruptions while Memory Sentry is on. The trade-off shows
up when you open the Spotify window again: it may take a moment longer to respond. If you
minimize Spotify and change tracks from the thumbnail preview or the miniplayer, this is
exactly the case it is made for.

This is an independent community project, not an official Spotify or Spicetify product. It is
still in testing — a release candidate, not the stable version yet — but the x64 build has been
in daily use for a while. If you try it, telling us how it went helps.

<div align="center">

![Memory Sentry dashboard inside Spotify, next to Windows Task Manager showing the Spotify process group at 67.7 MB.](assets/readme-banner.png)

*One session, not a controlled before-and-after benchmark.*

</div>

## Requirements

- Windows 10 or 11 desktop, x64 or ARM64.
- Spotify Desktop and [Spicetify CLI](https://spicetify.app/) for the same Windows user.

If you have an ARM64 PC, we especially want to hear from you: a short
[issue](https://github.com/yanlvl99/memory-sentry/issues) saying whether it worked helps a lot.

## Installation

1. Download the MSI matching your PC (`x64` or `arm64`) from
   [GitHub Releases](https://github.com/yanlvl99/memory-sentry/releases).
2. Run it as the same user that runs Spotify and Spicetify. **Do not run it as Administrator.**
3. When Spotify reloads, open **Memory Sentry** from its sidebar.

Those MSIs are the only supported way to install it. They are not signed, so Windows
SmartScreen may warn you about them. Do not turn off Windows security tools to get past that
warning.

Upgrade and uninstall: [Installation Guide](docs/INSTALLATION.md).

## Using it

- **Enabled** keeps Spotify's memory down in the background. **Disabled** stops applying
  limits and lets go of the ones already in place.
- **Optimize when** is where you choose when that starts: when Spotify is minimized, hidden in
  the tray, or on screen but not the window you are using. At least one option stays on; a
  fresh install starts with minimized and tray. There is a short delay before limiting kicks
  in.
- If the automatic limits are not what you want, set your own (4–256 MB) for each kind of
  Spotify process, or for a specific one by its tag. Your limits only apply in the background
  situations you picked — never while Spotify is in front of you. Automatic limits never go
  above 46 MB.

The full rules: [when limits apply](docs/SERVER.md#when-limits-apply).

## How it works

Spotify is not one program but several running side by side: one plays the audio, another
draws the window, another talks to the GPU, and so on. Memory Sentry finds each of them and
caps how much RAM each one keeps for itself — what Windows calls its **working set** — using
[`SetProcessWorkingSetSizeEx`](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-setprocessworkingsetsizeex).

That does not free Spotify's memory for good. The memory Spotify has reserved stays reserved,
and when you come back, some of it has to be pulled back into RAM — that is the short delay
you may notice.

Memory Sentry only touches Spotify's own processes, and how much you save depends on your
machine. There is no fixed number to promise.

## Privacy and security

Everything runs on your PC. Nothing about how you use it is sent anywhere: no usage data, no
analytics, no crash reports, no logs.

The only automatic request to the outside is a check for a newer version on GitHub Releases
when you open the dashboard, and the answer is reused for 24 hours. You can turn that off in
Settings. Nothing ever downloads or installs itself.

The dashboard and the memory program only talk to each other on your own PC (`127.0.0.1`),
using a secret created when you installed it.

Details: [PRIVACY.md](PRIVACY.md) and [SECURITY.md](SECURITY.md).

Found a bug, or have an idea? Open a
[GitHub issue](https://github.com/yanlvl99/memory-sentry/issues). The dashboard can copy your
version details for you, so you can check them before sending. Security problems go through
[private reporting](https://github.com/yanlvl99/memory-sentry/security/advisories/new) instead.

## Code signing policy

Code signing is not set up yet, and current downloads are unsigned. Once the project is approved:

Free code signing provided by SignPath.io, certificate by SignPath Foundation.

- Authors: [yanlvl99](https://github.com/yanlvl99)
- Reviewers: [yanlvl99](https://github.com/yanlvl99)
- Approvers: [yanlvl99](https://github.com/yanlvl99)
- Privacy policy: [PRIVACY.md](PRIVACY.md) — Memory Sentry collects no usage data.

Only release builds made from this repository's source code will be submitted for signing, and
each release is approved manually. Downloads published before signing is set up may still be
unsigned.

## Documentation

For users: [Installation](docs/INSTALLATION.md) · [When limits apply](docs/SERVER.md) ·
[Troubleshooting](docs/TROUBLESHOOTING.md) · [Privacy](PRIVACY.md) · [Security](SECURITY.md) ·
[Changelog](CHANGELOG.md)

For contributors: [Contributing](CONTRIBUTING.md) · [Development](docs/DEVELOPMENT.md) · [Frontend](docs/FRONTEND.md) ·
[Benchmarking](docs/BENCHMARKING.md) · [Release checklist](docs/RELEASE_CHECKLIST.md)

## License

[MPL-2.0](LICENSE). Older releases stay under the license they shipped with. The notices for
the third-party crates it uses are in
[THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt), which also comes in the installer's docs
folder.
