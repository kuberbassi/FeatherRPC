(() => {
  const ENDPOINT = "http://127.0.0.1:46273/update";

  function detectPlatform() {
    const h = location.hostname;
    if (h.includes("music.youtube.com")) return "YouTube Music";
    if (h.includes("netflix.com")) return "Netflix";
    if (h.includes("primevideo.com") || h.includes("amazon.")) return "Prime Video";
    if (h.includes("hotstar.com")) return "JioHotstar";
    return "Media";
  }

  function scrape() {
    const platform = detectPlatform();
    const video = document.querySelector("video");
    const isPlaying = video ? !video.paused && !video.ended : false;
    const positionSecs = video && Number.isFinite(video.currentTime) ? Math.floor(video.currentTime) : null;
    const durationSecs = video && Number.isFinite(video.duration) && video.duration > 0 ? Math.floor(video.duration) : null;

    let title = "";
    let subtitle = "";
    let artworkUrl = null;

    if (platform === "YouTube Music") {
      title = document.querySelector("ytmusic-player-bar .title")?.textContent?.trim() || "";
      subtitle = document.querySelector("ytmusic-player-bar .byline")?.textContent?.trim() || "";
      const imgSrc = document.querySelector("ytmusic-player-bar img.image, ytmusic-player-bar #thumbnail img")?.src || "";
      artworkUrl = imgSrc.startsWith("https://") ? imgSrc : null;
    } else if (platform === "Netflix") {
      title = document.querySelector("[data-uia='video-title']")?.textContent?.trim()
        || document.title.replace(" - Netflix", "").trim();
      subtitle = document.querySelector("[data-uia='video-title'] span:last-child")?.textContent?.trim() || "Watching on Netflix";
    } else if (platform === "Prime Video") {
      title = document.querySelector(".atvwebplayersdk-title-text")?.textContent?.trim()
        || document.title.replace("Prime Video:", "").trim();
      subtitle = document.querySelector(".atvwebplayersdk-subtitle-text")?.textContent?.trim() || "Watching on Prime Video";
    } else if (platform === "JioHotstar") {
      title = document.querySelector("h1, .title-text")?.textContent?.trim()
        || document.title.replace(" - JioHotstar", "").replace(" - Disney+ Hotstar", "").trim();
      subtitle = "Watching on JioHotstar";
    }

    if (navigator.mediaSession?.metadata) {
      const m = navigator.mediaSession.metadata;
      if (!title) title = m.title || "";
      if (!subtitle) subtitle = m.artist || m.album || "";
      if (!artworkUrl && m.artwork?.length) {
        const best = m.artwork[m.artwork.length - 1].src || "";
        if (best.startsWith("https://")) artworkUrl = best;
      }
    }

    if (!title) return;
    title = title.slice(0, 128);
    subtitle = (subtitle || platform).slice(0, 128);

    let shareUrl = location.href;
    if (platform === "YouTube Music") {
      try {
        const u = new URL(location.href);
        const vid = u.searchParams.get("v");
        if (vid) {
          if (!artworkUrl) {
            artworkUrl = `https://i.ytimg.com/vi/${vid}/hqdefault.jpg`;
          }
          if (positionSecs && positionSecs > 0) {
            u.searchParams.set("t", String(positionSecs));
          }
          shareUrl = u.toString();
        }
      } catch (_) {}
    }

    fetch(ENDPOINT, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        platform,
        title,
        subtitle,
        artwork_url: artworkUrl,
        url: shareUrl,
        is_playing: isPlaying,
        position_secs: positionSecs,
        duration_secs: durationSecs
      })
    }).catch(() => {});
  }

  setInterval(scrape, 2000);
})();
