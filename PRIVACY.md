# FeatherRPC & FeatherRPC Companion Privacy Policy

**Effective Date:** December 6, 2026

FeatherRPC and the **FeatherRPC Companion** browser extension are built to be 100% local and privacy-first.

## 1. Data Accessed
When you play media on supported websites (`music.youtube.com`, `netflix.com`, `primevideo.com`, `amazon.com/*/video/*`, `hotstar.com`, `jiohotstar.com`), the extension reads only the active media metadata shown on the page:
- Platform name (e.g., YouTube Music, Netflix, Prime Video, JioHotstar)
- Track or video title and artist/subtitle
- Playback state (`is_playing`), current position, and duration
- Public `https://` artwork/thumbnail URL

## 2. How Data Is Used & Transmitted
- All metadata is sent **only to `http://127.0.0.1:46273`** (your own computer's loopback address) so the FeatherRPC Windows desktop app can display your Rich Presence in the local Discord desktop client.
- **No external servers:** FeatherRPC Companion does **not** send, upload, store, or sell your browsing history, media activity, or personal data to any remote server or third party.
- **No analytics or tracking:** There are no telemetry SDKs, ads, cookies, or user accounts.

## 3. Data Retention & Controls
- Media metadata is held transiently in memory only while media is playing and cleared when paused or when the tab closes.
- You can enable **Privacy Mode** or **keyword filters** at any time in the FeatherRPC desktop tray menu, or uninstall the extension to stop all page access immediately.

## 4. Contact
Questions or issues can be reported at [github.com/kuberbassi/FeatherRPC](https://github.com/kuberbassi/FeatherRPC/issues).
