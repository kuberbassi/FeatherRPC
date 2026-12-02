<div align="center">
  <img src="assets/logo.svg" alt="FeatherRPC Logo" width="110" height="110" />
  <h1>FeatherRPC</h1>
  <p><strong>Ultra-lightweight, privacy-first Discord Rich Presence client in Rust.</strong></p>

  <p>
    <a href="https://github.com/kuberbassi/FeatherRPC/releases"><img src="https://img.shields.io/github/v/release/kuberbassi/FeatherRPC?style=flat-square&color=38bdf8" alt="Release"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue?style=flat-square" alt="MIT License"></a>
    <img src="https://img.shields.io/badge/platform-Windows-0f172a?style=flat-square" alt="Windows">
    <img src="https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square" alt="Rust">
  </p>
</div>

---

## Why FeatherRPC?

Most Discord Rich Presence clients ship an entire Electron/Chromium runtime just to read what's playing. **FeatherRPC** is written in pure Rust using native Windows APIs — no webviews, no background bloat, and a single tiny executable.

- **🪶 Ultra-Light:** ~2–4 MB binary, minimal RAM, near-zero CPU when idle.
- **🎛️ Tray-Only Control:** Everything lives in the system tray right-click menu — no clutter.
- **🧠 Smart Deferral:** Automatically steps aside for **Spotify** and **Crunchyroll** so Discord's built-in integrations are never overwritten.
- **📺 Streaming & Music Ready:** Works out of the box with **YouTube Music**, **Netflix**, **Prime Video**, **JioHotstar**, and any Windows media session via GSMTC.
- **🔒 Privacy-First:** 1-click **Privacy Mode**, keyword filtering (`incognito`, `inprivate`, etc.), and 100% local execution.
- **🛡️ Bulletproof Config:** Auto-backups (`config.toml.bak`), graceful fallback on syntax errors, and 1-click **Reset to Defaults** from the tray.
- **🔄 GitHub Auto-Updater:** Checks `kuberbassi/FeatherRPC` releases directly from the tray.

---

## Quick Start

1. Download the latest `feather-rpc.exe` from [Releases](https://github.com/kuberbassi/FeatherRPC/releases) (or build from source).
2. Run `feather-rpc.exe` — it appears quietly in your Windows system tray.
3. Right-click the tray icon to toggle **Privacy Mode**, **Platforms**, **Config**, or **Check for Updates**.

---

## Configuration (`config.toml`)

FeatherRPC auto-generates `config.toml` on first launch (stored in `%APPDATA%\kuberbassi\FeatherRPC\config\config.toml`). You can edit it anytime via **Tray → Config → Open config.toml**.

```toml
[general]
discord_app_id = "1300000000000000000"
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
```

> **Broke your config?** FeatherRPC never crashes — it falls back to safe defaults and lets you restore a clean file via **Tray → Config → Reset to Defaults**.

---

## Build from Source

```powershell
git clone https://github.com/kuberbassi/FeatherRPC.git
cd FeatherRPC
cargo build --release
```

The optimized binary will be at `target/release/feather-rpc.exe`.

---

## License

[MIT](LICENSE) © 2026 [kuberbassi](https://github.com/kuberbassi)
