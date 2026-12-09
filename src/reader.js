// Reader mode: rebuilds the page as plain black-and-white text from its main article.
// Runs inside the page. Returns how many characters it kept (0 = no article found,
// and then the page is left untouched).
(() => {
  // Score each block by the paragraph text inside it: a paragraph counts fully for its
  // parent and half for its grandparent, so the article body wins over the whole page.
  const scores = new Map();
  const add = (el, n) => el && scores.set(el, (scores.get(el) || 0) + n);
  for (const p of document.querySelectorAll("p")) {
    const n = p.textContent.trim().length;
    if (n < 40) continue;
    add(p.parentElement, n);
    add(p.parentElement && p.parentElement.parentElement, n / 2);
  }
  let top = null, best = 0;
  scores.forEach((s, el) => { if (s > best) { best = s; top = el; } });
  if (!top || best < 500) return 0;

  const title = (document.querySelector("h1") || {}).textContent || document.title;
  const page = document.createElement("article");
  const h = document.createElement("h1");
  h.textContent = title.trim();
  page.append(h);
  const taken = new Set();
  let kept = 0;
  for (const el of top.querySelectorAll("h2, h3, h4, p, li, blockquote, pre, img")) {
    if ([...taken].some((t) => t.contains(el))) continue; // already inside a kept block
    // Skip side boxes, menus, captions and hidden bits inside the article.
    const aside = el.closest('table, nav, aside, header, footer, form, figcaption, sup, [role="navigation"], [aria-hidden="true"], .infobox, .navbox, .reference, .mw-editsection');
    if (aside && top.contains(aside)) continue;
    taken.add(el);
    let out;
    if (el.tagName === "IMG") {
      const src = el.currentSrc || el.src;
      if (!src || el.width < 120) continue;
      out = document.createElement("img");
      out.src = src;
      out.alt = el.alt || "";
    } else {
      const text = el.textContent.trim();
      if (!text) continue;
      out = document.createElement(el.tagName === "LI" ? "p" : el.tagName.toLowerCase());
      out.textContent = (el.tagName === "LI" ? "• " : "") + text;
      kept += text.length;
    }
    page.append(out);
  }

  // Drop the page's own styles and use ours. adoptedStyleSheets is allowed even on
  // sites whose security policy blocks added <style> tags.
  document.querySelectorAll('link[rel="stylesheet"], style').forEach((s) => s.remove());
  for (const el of document.querySelectorAll("[style]")) el.removeAttribute("style");
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(`
    html, body { background: #000; color: #f5f5f7; margin: 0; }
    article { max-width: 680px; margin: 0 auto; padding: 96px 24px 160px;
      font: 20px/1.6 -apple-system, "SF Pro Text", sans-serif; }
    h1 { font-size: 40px; line-height: 1.15; font-weight: 700; margin: 0 0 40px; }
    h2, h3, h4 { font-weight: 600; margin: 48px 0 12px; line-height: 1.25; }
    p, blockquote, pre { margin: 0 0 20px; }
    blockquote { color: #a1a1a6; padding-left: 20px; border-left: 2px solid #48484a; }
    pre { white-space: pre-wrap; font: 15px/1.5 ui-monospace, monospace; color: #d1d1d6; }
    img { max-width: 100%; height: auto; border-radius: 12px; margin: 12px 0 28px; }
    ::selection { background: #f5f5f7; color: #000; }
  `);
  document.adoptedStyleSheets = [sheet];
  document.body.replaceChildren(page);
  window.scrollTo(0, 0);
  return kept;
})()
