// Quick sign-in: fills the page's email (or username) field and every password field
// (sign-up forms often ask twice), the way typing would, so the site notices. Then it
// submits, unless the form still has an empty required field, which gets the focus.
// Returns what happened: "submitted", "missing", "filled" or "none".
((email, password) => {
  const visible = (el) => el.getClientRects().length > 0 && !el.disabled && !el.readOnly;
  const inputs = [...document.querySelectorAll("input")].filter(visible);
  const passwords = inputs.filter((i) => i.type === "password");
  const named = (i) => `${i.name} ${i.id} ${i.autocomplete} ${i.placeholder} ${i.getAttribute("aria-label") || ""}`;
  const user =
    inputs.find((i) => i.type === "email") ||
    inputs.find((i) => ["text", "tel", ""].includes(i.type) && /mail|user|login|identifier|account/i.test(named(i)));
  if (!user && !passwords.length) return "none";
  // Sites built with React and similar ignore a plain `.value =`; the native setter
  // plus input/change events is what a real keystroke looks like to them.
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  const fill = (el, value) => {
    el.focus();
    setter.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };
  if (user) fill(user, email);
  passwords.forEach((p) => fill(p, password));
  const field = passwords[0] || user;
  const form = field.form;
  const scope = form ? [...form.querySelectorAll("input")].filter(visible) : inputs;
  const missing = scope.find((i) => i.required && !i.value && !["checkbox", "radio", "hidden"].includes(i.type));
  if (missing) {
    missing.focus();
    return "missing";
  }
  const button = (form || document).querySelector('button[type=submit], input[type=submit], button:not([type])');
  if (button && visible(button)) {
    button.click();
    return "submitted";
  }
  if (form) {
    form.requestSubmit();
    return "submitted";
  }
  field.focus();
  return "filled";
})
