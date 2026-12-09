// Picture in picture: pops the page's biggest video into a floating window, or brings
// it back if it's already floating. Returns what happened, for the toast.
(() => {
  const v = [...document.querySelectorAll("video")]
    .filter((v) => v.readyState > 0)
    .sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0];
  if (!v) return "none";
  // WebKit's own presentation-mode API works without a click on the video.
  if (v.webkitSupportsPresentationMode && v.webkitSupportsPresentationMode("picture-in-picture")) {
    const on = v.webkitPresentationMode === "picture-in-picture";
    v.webkitSetPresentationMode(on ? "inline" : "picture-in-picture");
    return on ? "off" : "on";
  }
  return "unsupported";
})()
