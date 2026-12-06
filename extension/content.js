(() => {
  const ENDPOINT = "http://127.0.0.1:46273/update";
  let lastReportedPlaying = false;
  let lastKey = "";
  let lastSentAt = 0;
  let lastPos = null;
  const HEARTBEAT_MS = 5000;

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
      const rawByline = document.querySelector("ytmusic-player-bar .byline")?.textContent?.trim() || "";
      const parts = rawByline.split("•").map((s) => s.trim()).filter(Boolean);
      subtitle =
        parts.length >= 2 && parts[1].toLowerCase() !== title.toLowerCase()
          ? `${parts[0]} • ${parts[1]}`
          : parts[0] || rawByline;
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

    if (!title) {
      if (lastReportedPlaying) {
        postUpdate(platform, "", "", null, false, null, null);
        lastReportedPlaying = false;
      }
      return;
    }
    title = title.slice(0, 128);
    subtitle = (subtitle || platform).slice(0, 128);

    if (platform === "YouTube Music" && !artworkUrl) {
      try {
        const vid = new URL(location.href).searchParams.get("v");
        if (vid) artworkUrl = `https://i.ytimg.com/vi/${vid}/mqdefault.jpg`;
      } catch (_) {}
    }
    if (artworkUrl && artworkUrl.includes("i.ytimg.com") && artworkUrl.includes("hqdefault.jpg")) {
      artworkUrl = artworkUrl.replace("hqdefault.jpg", "mqdefault.jpg");
    }

    if (!isPlaying && !lastReportedPlaying) return;

    const now = Date.now();
    const key = `${platform}|${title}|${subtitle}|${artworkUrl || ""}|${isPlaying}`;
    const expectedPos = lastPos !== null && isPlaying ? lastPos + (now - lastSentAt) / 1000 : null;
    const seeked =
      positionSecs !== null &&
      expectedPos !== null &&
      Math.abs(positionSecs - expectedPos) > 3;

    if (
      key === lastKey &&
      !seeked &&
      isPlaying &&
      now - lastSentAt < HEARTBEAT_MS
    ) {
      return;
    }

    postUpdate(platform, title, subtitle, artworkUrl, isPlaying, positionSecs, durationSecs);
    lastReportedPlaying = isPlaying;
    lastKey = key;
    lastSentAt = now;
    lastPos = positionSecs;
  }

  function postUpdate(platform, title, subtitle, artworkUrl, isPlaying, positionSecs, durationSecs) {
    fetch(ENDPOINT, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        platform,
        title,
        subtitle,
        artwork_url: artworkUrl,
        is_playing: isPlaying,
        position_secs: positionSecs,
        duration_secs: durationSecs
      })
    }).catch(() => {});
  }

  window.addEventListener("pagehide", () => {
    if (!lastReportedPlaying) return;
    const idleUpdate = JSON.stringify({
      platform: detectPlatform(),
      title: "",
      subtitle: "",
      artwork_url: null,
      is_playing: false,
      position_secs: null,
      duration_secs: null
    });
    navigator.sendBeacon(ENDPOINT, new Blob([idleUpdate], { type: "text/plain;charset=UTF-8" }));
    lastReportedPlaying = false;
  });

  setInterval(scrape, 2000);
})();
