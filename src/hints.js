// Link hints (⌘;): every link and button on screen gets a short letter label. Type a
// label to click it; Shift+label opens a link in a new tab. In copy mode (⌘⌥;) the
// label copies the link's address instead. Esc, scrolling or ⌘; again cancels.
// The labels live in a shadow root, so the page's styles can't change them.
(() => {
  const mode = "__MODE__";
  const old = document.getElementById("genz-hints");
  if (old) {
    old.dispatchEvent(new Event("genz-done"));
    return "closed";
  }
  const picks = mode === "copy"
    ? "a[href]"
    : "a[href], button, input:not([type=hidden]), textarea, select, summary, [role=button], [role=link], [role=tab], [onclick], [contenteditable=true]";
  const targets = [...document.querySelectorAll(picks)].filter((el) => {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2 || r.bottom < 0 || r.right < 0 || r.top > innerHeight || r.left > innerWidth) return false;
    const s = getComputedStyle(el);
    return s.visibility !== "hidden" && s.display !== "none" && Number(s.opacity) > 0.05;
  });
  if (!targets.length) return "none";

  // Labels from home-row letters first; two letters each once there are more than 26.
  const letters = "asdfjklghqwertyuiopzxcvbnm";
  const labels = targets.map((_, i) =>
    targets.length <= letters.length ? letters[i] : letters[Math.floor(i / letters.length) % letters.length] + letters[i % letters.length]
  );

  const host = document.createElement("div");
  host.id = "genz-hints";
  host.style.cssText = "position:fixed;inset:0;z-index:2147483647;pointer-events:none;";
  const root = host.attachShadow({ mode: "closed" });
  const style = document.createElement("style");
  style.textContent = `
    span { position: fixed; padding: 1px 5px; border-radius: 5px; font: 600 11px/15px -apple-system, system-ui, sans-serif;
      color: #0b0b0c; background: #f5f5f7; box-shadow: 0 1px 4px rgba(0,0,0,.45); text-transform: uppercase; }
    span.off { display: none; }
    b { color: #8e8e93; font-weight: 600; }`;
  root.append(style);
  const tags = targets.map((el, i) => {
    const r = el.getBoundingClientRect();
    const tag = document.createElement("span");
    tag.textContent = labels[i];
    tag.style.left = Math.max(0, r.left) + "px";
    tag.style.top = Math.max(0, r.top) + "px";
    root.append(tag);
    return tag;
  });
  document.documentElement.append(host);

  let typed = "";
  const done = () => {
    removeEventListener("keydown", onKey, true);
    removeEventListener("scroll", done, true);
    host.remove();
  };
  host.addEventListener("genz-done", done);

  const copy = (text) => {
    const area = document.createElement("textarea");
    area.value = text;
    area.style.cssText = "position:fixed;opacity:0;";
    document.body.append(area);
    area.select();
    document.execCommand("copy");
    area.remove();
  };

  const act = (el, newTab) => {
    if (mode === "copy") return copy(el.href);
    if (newTab && el.href) return window.open(el.href, "_blank");
    if (el.matches("input, textarea, select, [contenteditable=true]")) return el.focus();
    el.focus();
    el.click();
  };

  const onKey = (e) => {
    if (e.metaKey || e.ctrlKey) return; // app shortcuts still work
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.key === "Escape") return done();
    if (e.key === "Backspace") typed = typed.slice(0, -1);
    else if (e.key.length === 1) typed += e.key.toLowerCase();
    else return;
    let left = 0;
    labels.forEach((label, i) => {
      const on = label.startsWith(typed);
      tags[i].classList.toggle("off", !on);
      if (on) left++;
      // Already-typed letters turn grey, so you see what's left to type.
      tags[i].innerHTML = on ? `<b>${label.slice(0, typed.length)}</b>${label.slice(typed.length)}` : label;
    });
    const hit = labels.indexOf(typed);
    if (hit >= 0) {
      done();
      act(targets[hit], e.shiftKey);
    } else if (!left) {
      done();
    }
  };
  addEventListener("keydown", onKey, true);
  addEventListener("scroll", done, true);
  return "shown";
})();
