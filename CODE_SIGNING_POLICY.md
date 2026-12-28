# Code signing policy

Windows installers and binaries are currently **unsigned** (free open-source code signing via SignPath Foundation is deferred until the project reaches broader public visibility) and are verified via SHA-256 checksums (`checksums-sha256.txt`), optional Ed25519 detached signatures (`checksums-sha256.txt.sig`), and GitHub Artifact Attestations.

If SignPath Foundation is approved in the future:
Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

## Team roles
- **Committers and reviewers:** [@kuberbassi](https://github.com/kuberbassi) (repository owner; MFA enabled on GitHub and SignPath)
- **Approvers:** [@kuberbassi](https://github.com/kuberbassi) (every signing request requires manual approval)

## Signed vs. upstream binaries
Only first-party FeatherRPC binaries (`feather-rpc.exe` and the NSIS setup installer) compiled from this repository by GitHub Actions are intended for signing.

## Privacy policy
This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

See also [PRIVACY.md](PRIVACY.md). Network activity is limited to:
- Local Discord IPC (`discord-ipc-*`) on the user's machine.
- Checking `https://api.github.com/repos/kuberbassi/FeatherRPC/releases/latest` (and downloading official updates from GitHub Releases) when auto-update or manual update check is enabled.

## Uninstallation
Remove FeatherRPC via **Windows Settings → Apps → Installed apps → FeatherRPC → Uninstall** (or run `uninstall.exe` in `%LOCALAPPDATA%\Programs\FeatherRPC`).

For security reporting, see [SECURITY.md](SECURITY.md).
