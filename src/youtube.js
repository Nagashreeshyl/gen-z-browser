// Hides and skips YouTube video ads. YouTube serves ads from its own servers, so a
// block list can't stop them, and removing them from the video's data makes YouTube
// stall the video. So instead, the instant the player marks an ad (`.ad-showing`),
// this covers the player with your video's own thumbnail and "Skipping ad", mutes the
// ad, runs it at 16×, jumps to its end and presses Skip. The cover stays until your
// video is really playing, so there's no ad flash and no black loading screen.
// YouTube still waits roughly the ad's length before starting the video; letting the
// ad run and pressing Skip normally was tested and was slower (20 s for a 20 s ad).
// Runs on YouTube only, in Gen Z's own script world.
(() => {
  if (!/(^|\.)youtube\.com$/.test(location.hostname)) return;
  // The ad blocker hides the ad itself, but the home grid's cell around it stayed as
  // an empty black box. :has() hides the whole cell (and shelf) that holds an ad.
  const style = document.createElement("style");
  style.textContent =
    "ytd-rich-item-renderer:has(ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer)," +
    "ytd-rich-section-renderer:has(ytd-ad-slot-renderer, ytd-statement-banner-renderer)," +
    "ytd-reel-video-renderer:has(ytd-ad-slot-renderer){display:none!important}";
  (document.head || document.documentElement).append(style);
  let cover = null;
  let skipping = false;

  const thumbnail = () => {
    const id = new URLSearchParams(location.search).get("v");
    return id ? `url("https://i.ytimg.com/vi/${id}/hqdefault.jpg")` : "none";
  };

  const showCover = (player) => {
    if (cover && cover.isConnected) return;
    cover = document.createElement("div");
    cover.style.cssText =
      "position:absolute;inset:0;z-index:2147483647;pointer-events:none;" +
      "background:#000 center/cover no-repeat;display:flex;align-items:flex-end;justify-content:center;";
    cover.style.backgroundImage = thumbnail();
    const label = document.createElement("div");
    // YouTube holds the video back for about the ad's length even after it's skipped
    // (tested: about 11 s for a 15 s ad), so say so rather than look stuck.
    label.textContent = "Ad skipped · YouTube starts your video in a few seconds";
    label.style.cssText =
      "margin-bottom:24px;padding:6px 14px;border-radius:999px;font:500 13px -apple-system,system-ui;" +
      "color:#f5f5f7;background:rgba(0,0,0,.55);-webkit-backdrop-filter:blur(12px);backdrop-filter:blur(12px);";
    cover.append(label);
    player.append(cover);
  };

  const tick = () => {
    const player = document.querySelector(".html5-video-player");
    const video = player && player.querySelector("video");
    if (!video) return;
    if (player.classList.contains("ad-showing")) {
      showCover(player);
      skipping = true;
      video.muted = true;
      video.playbackRate = 16;
      if (isFinite(video.duration) && video.duration > 0 && video.currentTime < video.duration - 0.2) {
        video.currentTime = video.duration - 0.1;
      }
      document
        .querySelectorAll(".ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern")
        .forEach((b) => b.click());
      return;
    }
    if (skipping) {
      skipping = false;
      video.muted = false;
      video.playbackRate = 1;
    }
    // Your video is playing again: lift the cover.
    if (cover && video.readyState >= 3 && !video.seeking && !video.paused) {
      cover.remove();
      cover = null;
    }
  };

  // React the moment the player's class changes, and check 10 times a second as backup.
  let watched = null;
  setInterval(() => {
    const player = document.querySelector(".html5-video-player");
    if (player && player !== watched) {
      watched = player;
      new MutationObserver(tick).observe(player, { attributes: true, attributeFilter: ["class"] });
    }
    tick();
  }, 100);
})();
