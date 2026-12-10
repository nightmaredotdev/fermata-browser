// Fills a login into the page. Run by Fermata in the main frame only, with the login
// KeePassXC returned for this page's site; `host` is the site that was asked for, so a
// page that changed in the meantime gets nothing.
(host, login, password) => {
  if (location.host !== host) return 'moved';
  const visible = (el) =>
    !!(el.offsetWidth || el.offsetHeight || el.getClientRects().length) &&
    getComputedStyle(el).visibility !== 'hidden';
  const usable = (root) =>
    [...root.querySelectorAll('input')].filter((input) => !input.disabled && !input.readOnly && visible(input));
  const textual = (input) => /^(text|email|tel|)$/i.test(input.getAttribute('type') || '');
  const named = (input) =>
    /user|email|login|account|identifier|name/i.test([input.name, input.id, input.autocomplete].join(' '));
  // Frameworks track typed values, so the value is set the way typing sets it.
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
  const put = (input, value) => {
    input.focus();
    setter.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.dispatchEvent(new Event('change', { bubbles: true }));
  };

  // The form being typed in comes first, then the whole page.
  const active = document.activeElement instanceof HTMLInputElement ? document.activeElement : null;
  let inputs = usable(active?.form || document);
  let secret = inputs.find((input) => input.type === 'password');
  if (!secret && active?.form) {
    inputs = usable(document);
    secret = inputs.find((input) => input.type === 'password');
  }
  let user = null;
  if (secret) {
    // The username is the last text field before the password.
    user = inputs.slice(0, inputs.indexOf(secret)).filter(textual).pop() || null;
  } else {
    // A sign-in that asks for the username first, on its own page.
    user = (active && textual(active) ? active : null) || inputs.find((input) => textual(input) && named(input)) || null;
  }
  if (user && login) put(user, login);
  if (secret) put(secret, password);
  return secret ? (user && login ? 'both' : 'password') : user && login ? 'login' : 'none';
}
