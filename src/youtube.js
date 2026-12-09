// Skips YouTube video ads. YouTube serves its ads from its own servers, so a domain
// block list can't stop them. Instead, while the player says an ad is on
// (`.ad-showing`), this mutes it, jumps to its end and presses Skip; then it puts the
// sound and speed back for your video. Checked 4 times a second: costs next to nothing.
(() => {
  if (!/(^|\.)youtube\.com$/.test(location.hostname)) return;
  let skipping = false;
  setInterval(() => {
    const player = document.querySelector(".html5-video-player");
    const video = player && player.querySelector("video");
    if (!video) return;
    if (player.classList.contains("ad-showing")) {
      skipping = true;
      video.muted = true;
      video.playbackRate = 16;
      if (isFinite(video.duration) && video.duration > 0) video.currentTime = video.duration;
      document.querySelectorAll(".ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern")
        .forEach((b) => b.click());
    } else if (skipping) {
      skipping = false;
      video.muted = false;
      video.playbackRate = 1;
    }
  }, 250);
})();
