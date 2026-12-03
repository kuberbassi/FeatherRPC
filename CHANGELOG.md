# Changelog

## v1.0.0 (2026-12-02)

### Highlights
- **Ultra-lightweight Rust core:** Single ~1.8 MB Windows executable with zero Electron/Chromium overhead.
- **Tray-only dark mode UI:** Native Windows dark-mode tray menu with Privacy Mode, Show Timestamps, Run on Startup, Platforms, Config management, and GitHub Updater.
- **Plug & Play:** Built-in Discord Application ID with zero developer setup required.
- **Spotify-level Rich Presence:** Live synced progress bar (`Position + LastUpdatedTime`), YouTube Music / YouTube cover art cache, official platform badges, and embedded `.exe` icon.
- **Multi-activity support:** Skips Spotify and Crunchyroll sessions without blocking them, so Discord's built-in connections and games appear alongside FeatherRPC.
- **Optional Browser Companion (`extension/` v1.0.0):** Sends exact track, episode, poster art, and timestamped URLs from YouTube Music, Netflix, Prime Video, and JioHotstar over `127.0.0.1:46273`.
- **Security & Config resilience:** Enforces `https://` URLs and length caps on companion payloads, unifies privacy/keyword/platform filters, auto-backs up `config.toml.bak`, and provides 1-click **Reset to Defaults**.

### Fixes
- Clears stale Discord activity when browser playback stops or its page closes.
- Clarifies that Discord's activity label uses the registered application name and cannot dynamically show the artist.
- Reuses the Windows media-session manager and polls once per second to reduce repeated media API work.
- Ignores generic browser media sessions so unrelated browser video is not mislabeled as YouTube Music.
