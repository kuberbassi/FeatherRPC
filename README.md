<div align="center">
  <img src="assets/logo.png" alt="FeatherRPC Logo" width="120" height="120" />
  <h1>FeatherRPC</h1>
  <p><strong>Ultra-lightweight, privacy-first Discord Rich Presence client in Rust.</strong></p>
  <p><a href="https://kuberbassi.github.io/FeatherRPC/">Website</a> &bull; <a href="https://github.com/kuberbassi/FeatherRPC/releases">Releases</a> &bull; <a href="PRIVACY.md">Privacy Policy</a></p>

  <p>
    <a href="https://github.com/kuberbassi/FeatherRPC/releases"><img src="https://img.shields.io/github/v/release/kuberbassi/FeatherRPC?style=flat-square&color=38bdf8" alt="Release"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue?style=flat-square" alt="MIT License"></a>
    <img src="https://img.shields.io/badge/platform-Windows-0f172a?style=flat-square" alt="Windows">
    <img src="https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square" alt="Rust">
    <img src="https://img.shields.io/badge/size-~1.8%20MB-22c55e?style=flat-square" alt="Binary Size">
  </p>
</div>

---

## Features at a Glance

| Feature | What It Does |
| :--- | :--- |
| **Ultra-Light Core** | Pure Rust binary (~1.8 MB), ~3 MB RAM, zero Electron/Chromium bloat |
| **Tray-Only UI** | Dark-mode native Windows tray menu with zero background windows |
| **Plug & Play** | Download and run immediately with zero Discord Developer setup |
| **Multi-Activity Friendly** | Skips Spotify and Crunchyroll so Discord's built-in connections & games show alongside FeatherRPC |
| **Spotify-Level Cards** | Live synced progress bar, high-res album art, and platform badges |
| **Privacy-First** | 1-click Privacy Mode, keyword filters, and 100% local execution |
| **Bulletproof Config** | Auto-backups (`config.toml.bak`), safe fallback on errors, 1-click tray reset |
| **GitHub Updater** | Auto-checks releases periodically, updates tray status/tooltip, and supports 1-click (or `auto_install`) in-place self-updates |

---

## How It Works (Architecture)

```mermaid
flowchart LR
    A["Windows Media (GSMTC)<br/>YT Music, Netflix, Prime, Hotstar"] --> C["FeatherRPC Core (Rust)<br/>Privacy + Platform Filter"]
    B["Optional Browser Extension<br/>127.0.0.1:46273"] -.->|Richer Metadata| C
    C -->|YouTube Music / YouTube| D["Cover Art Cache"]
    C -->|Named Pipe IPC| E["Discord Desktop Client"]
    F["Tray Menu & config.toml"] --> C
```

---

## Quick Start

1. Download **`FeatherRPC-v1.6.0-Windows.zip`** (or standalone **`feather-rpc.exe`**) from [Releases](https://github.com/kuberbassi/FeatherRPC/releases).
2. Run `feather-rpc.exe`. It sits quietly in your Windows system tray.
3. Right-click the tray icon to toggle **Privacy Mode**, **Platforms**, **Run on Startup**, **Config**, or **Check for Updates**.

### Optional: Browser Companion Extension
FeatherRPC detects media from desktop apps using Windows Media Controls. To show browser playback from supported sites (and avoid misidentifying unrelated browser audio as YouTube Music), load the included extension for Netflix, Prime Video, JioHotstar, and YouTube Music:

1. Open `chrome://extensions` (or `edge://extensions`).
2. Enable **Developer Mode**.
3. Click **Load unpacked** and select the `extension` folder.

Discord's "Listening to ..." label comes from the registered name of the Discord Application ID and cannot change dynamically to the current artist. The track title and artist are shown in the activity card; you can set per-platform Application IDs in `config.toml` to use a different fixed label, such as "YouTube Music".

---

## Build from Source

```powershell
git clone https://github.com/kuberbassi/FeatherRPC.git
cd FeatherRPC
cargo build --release
```

Output binary: `target/release/feather-rpc.exe`

---

## License

[MIT](LICENSE) © 2026 [Kuber Bassi](https://kuberbassi.com) &bull; [me@kuberbassi.com](mailto:me@kuberbassi.com)
