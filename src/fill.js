// Quick sign-in: fills the page's email (or username) and password fields the way
// typing would, so the site notices, then presses the form's button.
// Many sites ask in two steps (Google, Microsoft, Amazon): email, "Next", then the
// password. This handles both: if there's no password field yet, it fills the email,
// presses Next, and waits up to 10 seconds for the password field. If the site loads a
// new page instead, the app runs this script again there (see `pending_fill`).
// Returns (as a promise) "submitted", "missing", "next", "filled" or "none".
async (email, password) => {
  // Every input, including those inside open shadow roots (web components).
  const deep = (root, out = []) => {
    for (const el of root.querySelectorAll("*")) {
      if (el.tagName === "INPUT") out.push(el);
      if (el.shadowRoot) deep(el.shadowRoot, out);
    }
    return out;
  };
  const visible = (el) => el.getClientRects().length > 0 && !el.disabled && !el.readOnly && getComputedStyle(el).visibility !== "hidden";
  const inputs = () => deep(document).filter(visible);
  const passwordsNow = () => inputs().filter((i) => i.type === "password");
  const label = (i) => `${i.name} ${i.id} ${i.autocomplete} ${i.placeholder} ${i.getAttribute("aria-label") || ""}`;
  const userField = () => {
    const all = inputs();
    return (
      all.find((i) => /username|email/.test(i.autocomplete)) ||
      all.find((i) => i.type === "email") ||
      all.find((i) => ["text", "tel", ""].includes(i.type) && /mail|user|login|identifier|account|phone/i.test(label(i)))
    );
  };

  // Sites built with React and similar ignore a plain `.value =`; the native setter
  // plus keyboard and input events is what a real keystroke looks like to them.
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  const fill = (el, value) => {
    el.focus();
    setter.call(el, value);
    el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: value }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };

  // The button that sends this step: the form's submit button, or a visible button
  // that says Sign in / Log in / Next / Continue.
  const words = /^(sign ?in|log ?in|login|next|continue|submit|sign ?up|create account|verify|weiter|suivant)\b/i;
  const press = (field) => {
    const form = field.form;
    const inForm = form && [...form.querySelectorAll('button[type=submit], input[type=submit], button:not([type])')].find(visible);
    const anywhere = [...document.querySelectorAll('button, [role=button], input[type=submit], a[role=button]')]
      .filter(visible)
      .find((b) => words.test((b.innerText || b.value || b.getAttribute("aria-label") || "").trim()));
    const button = inForm || anywhere;
    if (button) {
      button.click();
      return true;
    }
    if (form) {
      form.requestSubmit();
      return true;
    }
    // Last resort: Return in the field, which most sites listen for.
    for (const type of ["keydown", "keypress", "keyup"])
      field.dispatchEvent(new KeyboardEvent(type, { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true }));
    return true;
  };

  const finish = (passwords) => {
    const user = userField();
    if (user && user.value !== email) fill(user, email);
    passwords.forEach((p) => fill(p, password));
    const field = passwords[0];
    const scope = field.form ? [...field.form.querySelectorAll("input")].filter(visible) : inputs();
    const missing = scope.find((i) => i.required && !i.value && !["checkbox", "radio", "hidden"].includes(i.type));
    if (missing) {
      missing.focus();
      return "missing";
    }
    press(field);
    return "submitted";
  };

  const now = passwordsNow();
  if (now.length) return finish(now);
  const user = userField();
  if (!user) return "none";
  // Step one of two: the email, then Next, then wait for the password field.
  fill(user, email);
  press(user);
  for (let waited = 0; waited < 10000; waited += 250) {
    await new Promise((r) => setTimeout(r, 250));
    const later = passwordsNow();
    if (later.length) {
      await new Promise((r) => setTimeout(r, 300)); // let the field finish appearing
      return finish(passwordsNow());
    }
  }
  return "next";
}
