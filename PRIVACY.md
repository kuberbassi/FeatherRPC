# FeatherRPC Privacy Policy

**Effective date: December 31, 2026**

FeatherRPC is a Windows desktop app with an optional browser companion. Media detection and filtering happen on your PC. The app has no FeatherRPC account system, telemetry, advertising SDK or remote service that receives your playback history. Some optional features make direct network requests, described below.

## Information processed

When media is playing, FeatherRPC may process the media title, artist or subtitle, album, platform, playback state, position and duration, plus an artwork URL or lookup result. The desktop app obtains this information from Windows Global System Media Transport Controls (GSMTC). The companion extension reads equivalent active-page media fields only on its supported sites.

The app also stores its settings locally in `config.toml`, including Privacy Mode, platform switches, deferred app names, keyword filters and updater preferences. It may retain a backup named `config.toml.bak` when saving valid settings.

## Browser companion

The extension's content script is limited by its manifest to YouTube Music, Netflix, Prime Video, Amazon video pages, Hotstar and JioHotstar. It reads the active media title, subtitle, playback state, position/duration and available HTTPS artwork URL from those pages. The extension has no browser permissions and no analytics or account features.

The extension sends media metadata only to `http://127.0.0.1:46273`, the loopback address on the same PC, where the FeatherRPC desktop app accepts it. Generic browser sessions are excluded from native GSMTC detection because Windows does not reliably identify the playing tab. The extension is needed for supported browser and browser-PWA playback; the desktop executable by itself does not inspect browser tabs.

## Local filtering and Discord

Before creating an activity, the desktop app applies Privacy Mode, per-platform settings, deferred app names and case-insensitive keyword filters to media metadata. These are local controls. Privacy Mode suppresses FeatherRPC activity; filters do not control data handled independently by a media service or Discord.

For eligible playback, FeatherRPC sends activity fields to the Discord desktop client over Discord's local Windows named-pipe IPC. Discord may then process or display that activity according to your Discord account settings and Discord's own privacy practices. FeatherRPC does not send activity to a FeatherRPC-operated server.

## Network requests

The companion-to-app media handoff stays on loopback. The desktop app can make separate outbound requests for optional features:

- **Updates:** checks the configured GitHub Releases repository for release metadata and downloads a selected update from allowed GitHub release or GitHub object-storage URLs.
- **Music artwork lookup:** may query YouTube Music/YouTube endpoints to find artwork for media when needed.
- **Artwork referenced by the browser:** the companion supplies an HTTPS artwork URL to the local app. Discord may load artwork referenced in the activity according to Discord's own behavior.

These requests go to the named third-party services, not to a FeatherRPC analytics or media-history endpoint. Network providers may receive ordinary request metadata such as IP address under their own policies.

## Storage and retention

Playback metadata is held temporarily in app memory to build or update the current activity. Browser updates become stale and are ignored after a short timeout; the current activity is cleared when eligible playback ends or is filtered. FeatherRPC does not maintain a playback-history database. Local configuration and its backup remain until you remove them or uninstall/delete the app data.

## Landing page

The FeatherRPC landing page loads its Lenis smooth-scrolling stylesheet/script from unpkg and its Motion animation module from jsDelivr. Those CDN providers receive the ordinary connection data needed to deliver the files, such as your IP address and requested URL. The page does not use analytics or advertising trackers.

## Your controls

- Turn on **Privacy Mode** from the desktop tray menu to suppress FeatherRPC media activity.
- Disable individual platforms or edit keyword/deferred-app filters in the local configuration.
- Close FeatherRPC or uninstall the browser companion to stop its respective media detection path.
- Disable automatic update checks in configuration if you do not want the periodic GitHub release check.

## Changes and contact

This policy may be updated when the app's data flows change. Questions can be raised through [FeatherRPC GitHub Issues](https://github.com/kuberbassi/FeatherRPC/issues).
