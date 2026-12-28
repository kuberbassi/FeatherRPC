# Releasing FeatherRPC

Fully automatic via `.github/workflows/release.yml`.

- Every push to `main` (except docs/*.md changes, or commits containing `[skip ci]` / `chore(release)`) computes the next version = highest `v*` tag, patch + 1 (`scripts/release/next-version.mjs`).
- `windows` builds the release exe and the per-user NSIS installer (`installer/FeatherRPC.nsi`); `extension` zips the browser extension. Both stamp the version with `scripts/release/set-version.mjs` (Cargo.toml, extension/manifest.json).
- Only when all builds succeed, `release` creates tag + GitHub Release with `checksums-sha256.txt`, then commits the stamped versions to `main` as `chore(release): vX.Y.Z [skip ci]`.

## Artifacts
- `FeatherRPC-X.Y.Z-windows-x64-setup.exe` (installer; the auto-updater uses this)
- `FeatherRPC-X.Y.Z-chrome-extension.zip`
- `feather-rpc.exe` (legacy bridge so installs <= 1.6.0, which self-update by fetching this name, can migrate; can be dropped later)
- `checksums-sha256.txt`

## Minor / major bumps
Actions → Release → Run workflow → choose `bump` = `minor` or `major`.

## Secrets
None required (uses `GITHUB_TOKEN`; the workflow has `contents: write`). If `main` is branch-protected, allow github-actions to push, or the version commit-back step will fail.

## Auto-update / startup
The app checks ~10s after start and every 6h (`[updater] auto_install = true` by default), verifies the asset's sha256 digest and runs the installer `/S /UPDATE /R`. Launch-at-login is enabled on first run (HKCU Run key, `--autostart`), with the tray toggle "Run on Startup".


## Ed25519 Checksum Signing Public Key
Releases automatically sign `checksums-sha256.txt` → `checksums-sha256.txt.sig` using the repository's `UPDATE_SIGNING_PRIVATE_KEY` secret. Verify with:
```sh
node scripts/release/sign-checksums.mjs --verify checksums-sha256.txt checksums-sha256.txt.sig MCowBQYDK2VwAyEAg5w5S7E7GiBDJ6/6olVfLXb7UV9zxHkzEAeIuXd/p1o=
```
