<div align="center">
  <img src="assets/logo.png" alt="FeatherRPC logo" width="120" height="120" />
  <h1>FeatherRPC</h1>
  <p><strong>A lightweight, event-driven Discord Rich Presence client for Windows, written in Rust.</strong></p>
  <p>Show what you are listening to or watching with a native tray app and an optional browser companion.</p>
  <p><a href="https://feather.kuberbassi.com/">Website</a> &bull; <a href="https://github.com/kuberbassi/FeatherRPC/releases">Downloads</a> &bull; <a href="PRIVACY.md">Privacy</a></p>

  <p>
    <a href="https://github.com/kuberbassi/FeatherRPC/releases"><img src="https://img.shields.io/github/v/release/kuberbassi/FeatherRPC?style=flat-square&color=38bdf8" alt="Latest release"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--only-blue?style=flat-square" alt="GPL-3.0-only"></a>
    <img src="https://img.shields.io/badge/platform-Windows-0f172a?style=flat-square" alt="Windows">
    <img src="https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square" alt="Built with Rust">
    <img src="https://img.shields.io/badge/binary-~2%20MB-22c55e?style=flat-square" alt="Approximate binary size">
  </p>
</div>

---

FeatherRPC is a native Windows 10/11 system-tray app that turns active media into Discord Rich Presence. It uses Windows media controls for standalone desktop players and an optional Manifest V3 companion for supported browser playback. The Rust app has no embedded Electron or Chromium runtime.

## Features

- Reads standalone desktop playback through Windows Global System Media Transport Controls (GSMTC).
- Supports browser playback from YouTube Music, Netflix, Prime Video and JioHotstar through the companion extension.
- Sends activity to the Discord desktop app over its local named-pipe IPC interface.
- Filters activity locally by Privacy Mode, platform toggles, deferred apps and configurable title/artist keywords.
- Runs as a tray app with an event-driven idle loop, changed-activity checks and Windows working-set trimming.
- Includes configurable startup behavior, resilient local configuration backups and release updates.
- Ships as an approximately 2 MB Windows executable (release size can vary by build).

## Media detection and activity resolution

FeatherRPC resolves media from two sources:

```mermaid
flowchart LR
    A[Standalone desktop player] -->|Windows GSMTC session| D[Native media resolver]
    B[Supported browser tab or PWA] -->|Companion extension| C[127.0.0.1:46273]
    C --> D
    E[Privacy Mode, platform toggles, keyword filters] --> D
    D -->|Changed activity metadata| F[Discord IPC named pipe]
    F --> G[Discord desktop client]
```

### Native Windows media

The app reads active GSMTC sessions and their title, artist, album and timeline. It derives a display platform from the app ID and metadata, then applies the local filters before building a Discord activity. Playback position is advanced from the session timeline's last update time where Windows provides it.

Generic browser sessions are deliberately skipped. A browser's Windows media session often does not identify which tab is playing, so treating it as a named music or video service could publish unrelated audio. Browser media and browser PWAs therefore use the companion extension instead.

### Browser companion boundary

The Manifest V3 extension injects its content script only on its declared supported HTTPS media sites: YouTube Music, Netflix, Prime Video, Amazon video pages and Hotstar/JioHotstar. It reads the active page's visible media title, subtitle, playback state, timeline and available HTTPS artwork URL. It posts that payload to the FeatherRPC app at `http://127.0.0.1:46273`; it does not send playback metadata to a FeatherRPC server.

The extension requests no browser permissions and has one host permission for the local FeatherRPC endpoint. It is distributed as an unpacked extension ZIP, so installation requires Chrome or Edge Developer mode and **Load unpacked**. The desktop executable alone does not read browser tabs.

### Filtering and privacy controls

Filtering runs on the PC before the activity is sent to Discord. Privacy Mode suppresses media activity. Per-platform switches can disable a source, deferred app names can exclude native players such as Spotify, and `privacy.hide_keywords` checks title and artist text case-insensitively. Browser payloads pass through the same Privacy Mode, platform and keyword checks in the desktop app. These controls affect FeatherRPC's activity; they do not change what a media service or Discord independently collects.

## Discord IPC and idle behavior

FeatherRPC connects to the Discord desktop client's local `\\.\pipe\discord-ipc-0` through `discord-ipc-9` named pipes and sends the standard `SET_ACTIVITY` command. It retries after disconnects and clears the activity when no eligible media remains. Metadata changes are compared before writing, which avoids repeatedly sending an unchanged activity.

The Windows tray loop waits for events instead of continuously polling while idle. Media monitoring runs on a background worker, which checks periodically and wakes promptly when companion data or configuration changes. The app trims its Windows working set after startup, updater work and idle transitions. The ~2 MB figure describes the release executable on disk, not total runtime memory.

## Install

1. Download `feather-rpc.exe` or the Windows bundle from [GitHub Releases](https://github.com/kuberbassi/FeatherRPC/releases/latest).
2. Run `feather-rpc.exe`; FeatherRPC appears in the Windows system tray.
3. Right-click the tray icon to adjust Privacy Mode, platform filters, startup behavior and update settings.

### Enable browser media (optional)

1. Download and extract [`FeatherRPC-Browser-Extension.zip`](https://github.com/kuberbassi/FeatherRPC/releases/latest/download/FeatherRPC-Browser-Extension.zip), or use the `extension` folder in the Windows bundle.
2. Open `chrome://extensions` or `edge://extensions` and turn on **Developer mode**.
3. Choose **Load unpacked** and select the extracted extension folder.
4. Keep FeatherRPC running in the tray while using a supported media site.

## Configuration

FeatherRPC stores `config.toml` in the operating system's per-user application configuration directory. A valid previous config is backed up as `config.toml.bak` when saving changes. Defaults include:

```toml
[general]
privacy_mode = false
show_timestamps = true
defer_apps = ["spotify", "crunchyroll"]

[privacy]
hide_keywords = ["incognito", "inprivate", "private", "password"]

[platforms]
youtube_music = true
netflix = true
prime_video = true
jiohotstar = true
other_media = true

[updater]
check_on_startup = true
auto_install = false
repo = "kuberbassi/FeatherRPC"
```

## Network connections

Media events are processed locally and the companion uses loopback for the desktop handoff. Optional app behavior can still use the network: the updater checks GitHub Releases, and artwork lookup may query YouTube/YouTube Music endpoints. Discord activity is delivered to the local Discord desktop client, which then operates under Discord's own service behavior. See [PRIVACY.md](PRIVACY.md) for the data-flow details.

## Build from source

```powershell
git clone https://github.com/kuberbassi/FeatherRPC.git
cd FeatherRPC
cargo build --release
```

The Windows executable is written to `target/release/feather-rpc.exe`.

## Project links

- [Website](https://feather.kuberbassi.com/)
- [Releases](https://github.com/kuberbassi/FeatherRPC/releases)
- [Changelog](CHANGELOG.md)
- [Privacy policy](PRIVACY.md)

## License

[GPL-3.0-only](LICENSE) &copy; 2026 [Kuber Bassi](https://kuberbassi.com) &bull; [me@kuberbassi.com](mailto:me@kuberbassi.com)


Copyright © 2026 kuberbassi. Original project source code is licensed under the [GNU General Public License v3.0 only](LICENSE). Third-party components and assets retain their own licenses and notices.


## Code signing policy

See [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md) for signing status, team roles, privacy policy, and verification details. Windows installers and binaries are currently unsigned and verified with SHA-256 checksums and GitHub Artifact Attestations (free SignPath Foundation signing deferred until broader community visibility).
