# Changelog

## v1.6.0 (2026-12-06)

### Auto-Updater Overhaul (Mimora-Inspired)
- **Periodic background update checks:** Automatically checks GitHub releases 5 seconds after startup (with 60s offline retry) and every 4 hours thereafter, updating the tray menu to **`Install Update (vX.Y.Z)`** and the tray tooltip automatically without requiring a manual click.
- **1-click in-place self-updater:** Clicking **Install Update** downloads `feather-rpc.exe` directly from the verified GitHub release asset URL (`github.com/<repo>/releases/download/` or `objects.githubusercontent.com`), validates Windows PE `MZ` magic bytes and SHA-256 digest (when provided), atomically swaps the running binary, relaunches, and cleans up `.exe.old` on next boot (falling back to the browser release page on permission errors).
- **Semver comparison & optional `auto_install`:** Uses proper semantic version comparison (`is_newer_version`) instead of string inequality, and adds `[updater] auto_install = false` in `config.toml` for users who want silent automatic self-updates.

## v1.5.0 (2026-12-06)

### Performance & Resource Efficiency
- **Zero-wakeup tray event loop:** Replaced the 50 ms `PeekMessageW` polling loop with an event-driven `MsgWaitForMultipleObjectsEx` + `CreateEventW` loop (0% idle CPU and 0 wakeups/sec on the UI thread).
- **Working-set memory trimming:** Added Win32 `SetProcessWorkingSetSize` trimming after startup initialization, update checks, and idle transitions.
- **Dirty-checked Discord IPC & pipe backoff:** Skips redundant `SET_ACTIVITY` JSON serializations and named-pipe roundtrips when track/state/timestamps (within 2s) haven't changed, and backs off pipe reconnect attempts to 5s when Discord is closed.
- **Event-driven companion wakeup & adaptive polling:** Browser Companion `POST /update` wakes the background thread immediately via `Condvar`; steady polling uses 2s while playing and 4s while idle, and config snapshots only clone on version change.
- **Zero-spawn startup & single-instance check:** Replaced `reg.exe` subprocesses with native Win32 Registry APIs (`RegOpenKeyExW`/`RegQueryValueExW`/`RegSetValueExW`/`RegDeleteValueW`), and added a `Local\FeatherRPC_SingleInstance` mutex + ToolHelp snapshot fast path so `taskkill.exe` only runs when another instance is actually active.
- **Shared HTTP agent & extension deduplication (`extension/` v1.5.0):** Reuses a single `ureq::Agent` with timeouts and single-entry cache eviction in `artwork.rs`, and deduplicates `content.js` companion POSTs to state changes, seeks (>3s), or 5s heartbeats while playing.

### Fixes
- Moved manual tray "Check for Updates" network requests off the UI thread with an in-flight guard so the tray menu stays responsive.
- Fixed browser media classification so generic browser sessions aren't mislabeled as YouTube Music.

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
