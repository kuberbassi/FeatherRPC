const ENDPOINT = "http://127.0.0.1:46273/update";
const HEALTH_URL = "http://127.0.0.1:46273/health";

async function sendToDesktop(payload, keepalive = false) {
  try {
    await fetch(ENDPOINT, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
      keepalive
    });
    return true;
  } catch (_) {
    return false;
  }
}

async function checkDesktopHealth() {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 1200);
  try {
    const res = await fetch(HEALTH_URL, {
      method: "GET",
      signal: controller.signal
    });
    return res.ok;
  } catch (_) {
    return false;
  } finally {
    clearTimeout(timer);
  }
}

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (!msg || typeof msg !== "object") return false;

  if (msg.type === "FEATHER_UPDATE") {
    sendToDesktop(msg.payload, Boolean(msg.keepalive)).then((ok) => sendResponse({ ok }));
    return true;
  }

  if (msg.type === "FEATHER_HEALTH") {
    checkDesktopHealth().then((connected) => sendResponse({ connected }));
    return true;
  }

  return false;
});
