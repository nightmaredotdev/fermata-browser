(() => {
  if (location.protocol !== 'https:' && location.protocol !== 'http:') return;
  // Scripts run before <html> exists, so styles are attached once it does.
  const attach = (node) => {
    if (document.documentElement) return document.documentElement.append(node);
    new MutationObserver((_, observer) => {
      if (!document.documentElement) return;
      observer.disconnect();
      document.documentElement.append(node);
    }).observe(document, { childList: true });
  };
  const CONTAINERS = '[id*="consent" i],[class*="consent" i],[id*="cookie" i],[class*="cookie" i],[id*="gdpr" i],[class*="gdpr" i],[id*="cmp" i],[class*="cmp" i],[id^="sp_message"],[aria-label*="consent" i],[aria-label*="cookie" i],[aria-label*="privacy" i],[role="dialog"],[aria-modal="true"],#usercentrics-root,#didomi-host,.fc-consent-root';
  const TOPIC = /cookie|consent|privacy|gdpr|partners|vendors/i;
  const REJECT = /^(reject|decline|refuse|deny|disagree)( all)?( cookies| optional cookies| additional cookies| non-essential cookies| non-required| all non-required)?$|^(i )?do not (consent|accept|agree)$|^(only|use only|allow only|accept only) (strictly )?(necessary|essential|required)( cookies)?$|^(strictly )?(necessary|essential|required) (cookies )?only$|^continue without (accepting|agreeing|consenting)$/;
  const PAID = /subscri|abonn|abbon|pay|€|\$|£/i;
  // Known consent dialogs are hidden from the first frame and rejected while hidden.
  // One without a reject button is shown again after a few seconds.
  const KNOWN = 'ytd-consent-bump-v2-lightbox,tp-yt-iron-overlay-backdrop,#onetrust-consent-sdk,#CybotCookiebotDialog,#CybotCookiebotDialogBodyUnderlay,.fc-consent-root,#usercentrics-root,#didomi-host,.qc-cmp2-container,[id^="sp_message_container"],#truste-consent-track,.truste_box_overlay,#cmpbox,#cmpwrapper,#cookiescript_injected,.cky-consent-container,#iubenda-cs-banner,#axeptio_overlay';
  const hide = document.createElement('style');
  hide.textContent = KNOWN + '{opacity:0!important;pointer-events:none!important}';
  attach(hide);
  const reveal = () => hide.remove();
  const clicked = new WeakSet();
  let clicks = 0;

  const labelledBy = (el) => {
    const id = el.getAttribute('aria-labelledby');
    const ref = id && document.getElementById(id.split(' ')[0]);
    return ref ? ref.textContent : '';
  };
  const tidy = (text) => text.replace(/\s+/g, ' ').trim().replace(/[.!]$/, '').toLowerCase();
  // label() reads the rendered text; quickLabel() reads the raw text, which needs no layout.
  const label = (el) => tidy(el.innerText || el.value || el.getAttribute('aria-label') || labelledBy(el) || '');
  const quickLabel = (el) => tidy(el.textContent || el.value || el.getAttribute('aria-label') || labelledBy(el) || '');
  const visible = (el) => el.getClientRects().length > 0 && getComputedStyle(el).visibility !== 'hidden';

  // Some sites style plain elements as buttons (steam), so "btn" classes count too, as
  // do elements made clickable by a script framework (awwwards' "Reject all" is a
  // <strong data-action="click->…">) or made focusable.
  const BUTTONS = 'button,[role="button"],a,input[type="button"],input[type="submit"],[class*="btn" i],[onclick],[data-action*="click" i],[tabindex="0"]';
  const press = (button, text) => {
    if (clicked.has(button) || text.length > 40 || !REJECT.test(text) || PAID.test(text) || !visible(button)) return false;
    clicked.add(button);
    button.click();
    return true;
  };

  function scan(root) {
    for (const box of root.querySelectorAll(CONTAINERS)) {
      if (box.shadowRoot && scan(box.shadowRoot)) return true;
      if (!TOPIC.test(box.textContent.slice(0, 4000))) continue;
      for (const button of box.querySelectorAll(BUTTONS)) {
        if (press(button, label(button))) {
          hideBox(box);
          return true;
        }
      }
      // Plain text that is clickable (shows the hand pointer) and says exactly "reject
      // all" or the like, as some banners have instead of buttons.
      for (const text of box.querySelectorAll('span,strong,b,em,p,div,label,li')) {
        if (text.children.length || !REJECT.test(quickLabel(text))) continue;
        if (getComputedStyle(text).cursor === 'pointer' && press(text, label(text))) {
          hideBox(box);
          return true;
        }
      }
    }
    return false;
  }

  // The banner around a reject button: the nearest box pinned to the screen whose text
  // is about cookies, or else the outermost box marked as a consent dialog with such
  // text. Some banners (x.com) carry no consent or dialog markers at all, only the
  // pinning; others pin their row of buttons separately (amazon), so a pinned box
  // without that text is passed over.
  const bannerBox = (button) => {
    let marked = null;
    let box = button.parentElement;
    for (let depth = 0; box && box !== document.body && depth < 12; depth += 1, box = box.parentElement) {
      const position = getComputedStyle(box).position;
      const pinned = position === 'fixed' || position === 'sticky';
      if (pinned && TOPIC.test(box.textContent.slice(0, 4000))) return box;
      if (box.matches(CONTAINERS)) marked = box;
    }
    return marked && TOPIC.test(marked.textContent.slice(0, 4000)) ? marked : null;
  };
  const hidden = [];
  const hideBox = (box) => {
    box.style.setProperty('opacity', '0', 'important');
    box.style.setProperty('pointer-events', 'none', 'important');
    hidden.push(box);
  };
  const revealAll = () => {
    reveal();
    for (const box of hidden.splice(0)) {
      box.style.removeProperty('opacity');
      box.style.removeProperty('pointer-events');
    }
  };
  // A reject button can arrive before it is shown, or before the banner's text about
  // cookies. Such buttons are looked at again just before each frame is drawn, so the
  // banner is still answered before it appears. Nothing runs while none are waiting.
  const pending = new Set();
  let watching = true;
  const recheck = () => {
    for (const button of pending) {
      if (!button.isConnected || clicked.has(button)) pending.delete(button);
      else if (refuse(button)) {
        pending.clear();
        break;
      }
    }
    if (pending.size && watching && clicks < 3) requestAnimationFrame(recheck);
  };
  // Hides the banner around a reject button and answers it.
  const refuse = (button, canWait) => {
    const quick = quickLabel(button);
    if (quick.length > 40 || !REJECT.test(quick) || PAID.test(quick) || clicked.has(button)) return false;
    const box = bannerBox(button);
    if (box && visible(button) && press(button, label(button))) {
      hideBox(box);
      clicks += 1;
      setTimeout(revealAll, 2000);
      return true;
    }
    if (canWait && watching && pending.size < 20 && !pending.has(button)) {
      if (!pending.size) requestAnimationFrame(recheck);
      pending.add(button);
    }
    return false;
  };
  function scanButtons() {
    for (const button of document.querySelectorAll(BUTTONS)) {
      if (refuse(button)) return true;
    }
    return false;
  }

  // While the page loads, new elements are looked at as they are added, before they
  // are drawn, so a banner can be answered without ever showing. Only additions that
  // contain a reject-type word are inspected, and the watch ends ten seconds after the
  // page has loaded. A button's text can arrive after the button itself, so added
  // text is traced back to its button.
  // Code and styles are not page text.
  const CODE = /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE)$/;
  const WORDS = /reject|decline|refuse|deny|disagree|necessary|essential|required|without|consent/i;
  const watcher = new MutationObserver((records) => {
    if (clicks >= 3) return stopWatching();
    for (const record of records) {
      for (const node of record.addedNodes) {
        if (!node.isConnected) continue;
        if (node.nodeType === 3) {
          if (CODE.test(node.parentElement?.tagName)) continue;
          // Text inside a button, or in an element a button names as its label.
          const parent = WORDS.test(node.data) && node.parentElement;
          const button = parent && (parent.closest(BUTTONS) ||
            (parent.id && document.querySelector('[aria-labelledby~="' + CSS.escape(parent.id) + '"]')));
          if (button && refuse(button, true)) return;
          continue;
        }
        if (node.nodeType !== 1 || CODE.test(node.tagName)) continue;
        const text = node.textContent;
        if (node.matches(BUTTONS)) {
          if (refuse(node, true)) return;
          continue;
        }
        if (!WORDS.test(text)) continue;
        for (const button of node.querySelectorAll(BUTTONS)) if (refuse(button, true)) return;
      }
    }
  });
  watcher.observe(document, { childList: true, subtree: true });
  const stopWatching = () => {
    watching = false;
    pending.clear();
    watcher.disconnect();
    // A known dialog still unanswered (its buttons came late, as YouTube's can on a
    // slow start) is looked at a few more times; nothing runs on other pages.
    if (!clicks && document.querySelector(KNOWN)) {
      for (const seconds of [5, 15, 30, 50]) setTimeout(() => check(60), seconds * 1000);
    }
  };

  // Most banners come from a few consent services, each with its own documented way to
  // refuse everything (the same as its "reject all", or saving with nothing ticked),
  // which also covers banners whose refusal sits in a submenu. Only an unanswered
  // banner is refused, so a choice made on the site stays.
  const providers = () => {
    const w = window;
    try {
      if (w.OneTrust?.RejectAll && w.OneTrust.IsAlertBoxClosed?.() === false) {
        w.OneTrust.RejectAll();
        return true;
      }
      if (w.Cookiebot?.submitCustomConsent && w.Cookiebot.hasResponse === false) {
        w.Cookiebot.submitCustomConsent(false, false, false);
        return true;
      }
      if (w.Didomi?.setUserDisagreeToAll && w.Didomi.shouldConsentBeCollected?.()) {
        w.Didomi.setUserDisagreeToAll();
        return true;
      }
      if (w.UC_UI?.denyAllConsents && w.UC_UI.isInitialized?.() && w.UC_UI.isConsentRequired?.()) {
        w.UC_UI.denyAllConsents().then(() => w.UC_UI.closeCMP?.());
        return true;
      }
      // Usercentrics' newer interface answers later; one attempt runs at a time.
      const uc = w.__ucCmp;
      if (uc?.denyAllConsents && !ucBusy) {
        ucBusy = true;
        Promise.resolve(uc.isInitialized())
          .then((ready) => ready && uc.isConsentRequired())
          .then((required) => required &&
            uc.denyAllConsents().then(() => uc.saveConsents()).then(() => uc.closeCmp()).then(() => {
              clicks = 3;
              setTimeout(revealAll, 2000);
            }))
          .catch(() => {})
          .finally(() => { ucBusy = false; });
      }
    } catch (e) {}
    return false;
  };
  let ucBusy = false;

  // Dialogs stay until answered, so a few checks find them without reacting to every
  // change on the page: at load, then 1, 3 and 8 seconds later (and later still for a
  // known dialog left unanswered, see stopWatching).
  const check = (seconds) => {
    if (clicks < 3 && providers()) {
      clicks = 3;
      setTimeout(revealAll, 2000);
    } else if (document.body && clicks < 3 && scan(document)) {
      clicks += 1;
      setTimeout(revealAll, 2000);
    } else if (document.body && clicks < 3 && scanButtons()) {
      // refuse() counted the click and scheduled the reveal.
    } else if (seconds >= 8 || (seconds >= 3 && !clicks && document.querySelector(KNOWN))) {
      reveal();
    }
  };
  let stopTimer = 0;
  const start = () => {
    check(0);
    for (const seconds of [1, 3, 8]) setTimeout(() => check(seconds), seconds * 1000);
    stopTimer = setTimeout(stopWatching, 10000);
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true });
  else start();

  // A site that switches pages without loading (Twitch, from one channel to the next)
  // gets the same 10 seconds of watching for each new page.
  let path = location.pathname;
  window.navigation?.addEventListener('currententrychange', () => {
    if (location.pathname === path || !document.body) return;
    path = location.pathname;
    if (!watching) {
      watching = true;
      watcher.observe(document, { childList: true, subtree: true });
    }
    clearTimeout(stopTimer);
    stopTimer = setTimeout(stopWatching, 10000);
    for (const seconds of [1, 3, 8]) setTimeout(() => check(seconds), seconds * 1000);
  });
})();
