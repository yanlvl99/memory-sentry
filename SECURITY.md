# Security Policy

## Reporting a vulnerability

Please do not publish exploit details for a live issue before maintainers have had a chance to investigate. Report vulnerabilities privately through GitHub private vulnerability reporting: [Report a vulnerability](https://github.com/yanlvl99/memory-sentry/security/advisories/new).

For everything else, contact is through [GitHub issues](https://github.com/yanlvl99/memory-sentry/issues). For a bug report, paste the redacted diagnostic from the dashboard (Settings → Copy diagnostics, and Copy versions for the version block); it contains no token, file paths, PIDs, track names or raw error text. Review any log file yourself before attaching it to a public issue.

## Antivirus false positives

A false-positive detection is not a vulnerability and does not need private reporting. Open a normal [issue](https://github.com/yanlvl99/memory-sentry/issues) with the antivirus name, the exact detection name and the Memory Sentry version. Do not disable your antivirus or SmartScreen to install.

## Security design

- Runs without administrator privileges.
- Restricts its local API to the loopback address and an internal per-install token.
- Requires an allowed Spotify HTTPS origin.
- Verifies process creation identity before changing or restoring working-set limits.
- Records each cap it applies before it takes effect, so shutdown and the next launch can release it back to the Windows default limits.
- Applies the [episode policy](docs/SERVER.md#current-behavior) to Spotify's process tree only.
- Sends no telemetry.
- Does not disable antivirus, SmartScreen, Windows Firewall, or execution-policy controls.

## Release trust

Windows code signing and provenance attestations should be enabled when maintainers have the required credentials and workflow configuration. An unsigned build may still show SmartScreen warnings.
