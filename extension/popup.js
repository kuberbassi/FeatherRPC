(() => {
  const dot = document.getElementById("dot");
  const statusText = document.getElementById("status-text");
  const statusHint = document.getElementById("status-hint");

  chrome.runtime.sendMessage({ type: "FEATHER_HEALTH" }, (res) => {
    if (chrome.runtime.lastError || !res?.connected) {
      dot.className = "dot warn";
      statusText.textContent = "FeatherRPC Desktop Not Detected";
      statusHint.textContent = "Launch FeatherRPC on Windows to sync playback to Discord.";
      return;
    }

    dot.className = "dot ok";
    statusText.textContent = "Connected to FeatherRPC";
    statusHint.textContent = "Ready to bridge media metadata locally (127.0.0.1:46273).";
  });
})();
