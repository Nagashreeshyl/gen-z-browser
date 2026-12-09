// Password manager: when a form with a filled password field is sent, tell Gen Z the
// site, username and password so it can offer to save them. This runs in Gen Z's own
// script world, which the page's scripts can't see; private tabs don't get it.
(() => {
  const local = /^(localhost|127\.0\.0\.1)$/.test(location.hostname);
  if (location.protocol !== "https:" && !local) return;
  const visible = (el) => el.getClientRects().length > 0;
  let last = "";
  const grab = (root) => {
    const inputs = [...(root || document).querySelectorAll("input")].filter(visible);
    const password = inputs.find((i) => i.type === "password" && i.value);
    if (!password) return;
    const before = inputs.slice(0, inputs.indexOf(password)).reverse();
    const user =
      before.find((i) => i.type === "email" && i.value) ||
      before.find((i) => ["text", "tel", ""].includes(i.type) && i.value);
    const name = user ? user.value.trim() : "";
    const key = `${name}\n${password.value}`;
    if (key === last) return;
    last = key;
    window.webkit.messageHandlers.genzPassword.postMessage(
      JSON.stringify({ user: name, password: password.value }),
    );
  };
  // Forms sent with Return or a submit button, and sites that sign in with a script
  // on a button click instead of a real form.
  document.addEventListener("submit", (e) => grab(e.target), true);
  document.addEventListener("click", (e) => {
    const b = e.target.closest && e.target.closest("button, input[type=submit], [role=button]");
    if (b) setTimeout(() => grab(b.form || document), 0);
  }, true);
  document.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && e.target.type === "password") grab(e.target.form || document);
  }, true);
})();
