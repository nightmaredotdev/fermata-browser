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
  const TOPIC = /cookie|consent|privacy|gdpr|partners|vendors|datenschutz|confidentialit|privacidad|privacit|donn[eé]es|daten/i;
  const REJECT = /^(reject|decline|refuse|deny|disagree)( all)?( cookies| optional cookies| additional cookies| non-essential cookies| non-required| all non-required)?$|^(i )?do not (consent|accept|agree)$|^(only|use only|allow only|accept only) (strictly )?(necessary|essential|required)( cookies)?$|^(strictly )?(necessary|essential|required) (cookies )?only$|^continue without (accepting|agreeing|consenting)$|^(tout refuser|refuser|refuser tout|continuer sans accepter)$|^(alle ablehnen|ablehnen|nur (notwendige|erforderliche|essenzielle)( cookies)?)$|^(rechazar|rechazar todo|rechazar todas|rechazar todas las cookies|solo necesarias)$|^(rifiuta|rifiuta tutto|rifiuta tutti)$|^(rejeitar|rejeitar tudo|recusar|recusar tudo)$|^(weigeren|alles weigeren|alle weigeren)$/;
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

  const label = (el) => (el.innerText || el.value || el.getAttribute('aria-label') || '')
    .replace(/\s+/g, ' ').trim().replace(/[.!]$/, '').toLowerCase();
  const visible = (el) => el.getClientRects().length > 0 && getComputedStyle(el).visibility !== 'hidden';

  function scan(root) {
    for (const box of root.querySelectorAll(CONTAINERS)) {
      if (box.shadowRoot && scan(box.shadowRoot)) return true;
      if (!TOPIC.test(box.textContent.slice(0, 4000))) continue;
      for (const button of box.querySelectorAll('button,[role="button"],a,input[type="button"],input[type="submit"]')) {
        const text = label(button);
        if (clicked.has(button) || text.length > 40 || !REJECT.test(text) || PAID.test(text) || !visible(button)) continue;
        clicked.add(button);
        button.click();
        return true;
      }
    }
    return false;
  }

  // Dialogs stay until answered, so a few checks find them without reacting to every
  // change on the page: at load, then 1, 3 and 8 seconds later.
  const check = (seconds) => {
    if (document.body && clicks < 3 && scan(document)) {
      clicks += 1;
      setTimeout(reveal, 2000);
    } else if (seconds >= 8 || (seconds >= 3 && !clicks && document.querySelector(KNOWN))) {
      reveal();
    }
  };
  const start = () => {
    check(0);
    for (const seconds of [1, 3, 8]) setTimeout(() => check(seconds), seconds * 1000);
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', start, { once: true });
  else start();
})();
