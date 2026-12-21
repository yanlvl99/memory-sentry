# Security Policy

Português (Brasil): [SECURITY.pt-BR.md](SECURITY.pt-BR.md)

## Reporting a vulnerability

Please do not publish exploit details for a live issue before maintainers have had a chance to
investigate. Report vulnerabilities privately through GitHub private vulnerability reporting:
[Report a vulnerability](https://github.com/yanlvl99/memory-sentry/security/advisories/new).

For everything else, use [GitHub issues](https://github.com/yanlvl99/memory-sentry/issues). For
a bug report, paste the details copied from the dashboard (**Copy details**, and **Copy
versions** for the version block). They contain no secret, file paths, process IDs, track names
or raw error text. The Debug mode copies in Details (**Copy status JSON**, **Copy activity log**) are
raw instead, process IDs included. Review those, and any log file, yourself before attaching
them to a public issue.

## Antivirus false positives

A false-positive detection is not a vulnerability and does not need private reporting. Open a
normal [issue](https://github.com/yanlvl99/memory-sentry/issues) with the antivirus name, the
exact detection name and your Memory Sentry version. Do not disable your antivirus or
SmartScreen to install.

## Security design

- Runs without administrator rights.
- The dashboard connection only listens on this PC, requires the secret created for your
  install, and only accepts requests from Spotify.
- Verifies a process is still the same one before changing or releasing its limit.
- Records each limit before it takes effect, so shutdown and the next launch can release it
  back to the Windows defaults.
- Only ever limits Spotify's processes; see [when limits apply](docs/SERVER.md#when-limits-apply).
- Sends no usage data anywhere.
- Does not disable antivirus, SmartScreen, Windows Firewall or execution-policy controls.

## Release trust

Releases are currently unsigned: there is no code signing or provenance attestation yet, so
Windows may show SmartScreen warnings. Only download from the official GitHub Releases page.
Only the latest release is supported; report problems against it, not older builds.
