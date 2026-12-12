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
  const TOPIC = /cookie|consent|privacy|gdpr|partners|vendors|privacidad|consentimiento/i;
  const REJECT = /^(reject|decline|refuse|deny|disagree)( all)?( cookies| optional cookies| additional cookies| non-essential cookies| non-required| all non-required)?$|^(i )?do not (consent|accept|agree)$|^(only|use only|allow only|accept only) (strictly )?(necessary|essential|required)( cookies)?$|^(strictly )?(necessary|essential|required) (cookies )?only$|^continue without (accepting|agreeing|consenting)$|^(rechazar|rechazar todo|rechazar todas|rechazar todas las cookies|solo necesarias|solo las necesarias|denegar|no acepto|continuar sin aceptar)$/;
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
  // Only with the "Answer age checks as an adult" setting on (off by default; Fermata
  // puts `true` or `false` in place of FERMATA_AGE_GATES): age gates that only ask
  // visitors to declare their age are answered with a birth date of 1 January 2000,
  // before they are drawn. Sign-up forms are left alone: the
  // gate has to talk about checking age, hold nothing but the date and its button, and
  // appear before the user has clicked or typed on the page.
  const AGE = /verify (your )?age|confirm (your )?age|age (verification|check|gate|restricted)|(over|at least|older than) (18|21)\b|\b(18|21) (years|or older|and over)|\b(18|21)\+|date of birth|birth ?date|legal (drinking )?age|enter your (birth|age)|when were you born|year of birth|adult (content|material|website|site)|adults only|(sexually )?explicit (content|material)|\bnsfw\b|intended for certain audiences|mature-rated|may not be appropriate for you to watch|\b(18|21) años\b|mayor de edad|fecha de nacimiento|naciste|año de nacimiento|verifica\w* (tu )?edad|contenido (para )?adultos/i;
  const YES = /^(yes|yes,? i am( over (18|21))?|yes,? i'?m (over )?(18|21)( or older)?|i am (over )?(18|21)( years)?( old)?( or older)?|i'?m (over )?(18|21)( or older)?|i am of legal (drinking )?age|(i am )?(18|21)\+|enter|enter (the )?site|enter now|continue|confirm|verify|view page|start watching|sí|si|soy mayor de edad|tengo (18|21) años( o más)?|entrar|continuar|acceder|confirmar)$/;
  const SUBMIT = /^(view page|enter|enter (the )?site|continue|submit|confirm|verify|ok|go|send|enviar|entrar|continuar|confirmar|verificar|acceder)$/;
  const MONTH = /^(jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec|ene|abr|ago|dic)/;
  let acted = false;
  const listenForUser = () => {
    for (const type of ['pointerdown', 'keydown']) {
      addEventListener(type, (event) => { if (event.isTrusted) acted = true; }, { capture: true, once: true });
    }
  };
  listenForUser();

  // What part of a birth date a field asks for, if any. Remembered per field, so long
  // lists (countries) are not read again on every check.
  const kinds = new WeakMap();
  const dateKind = (el) => {
    const key = el.tagName === 'SELECT' ? el.options.length : el.placeholder + el.name + el.type;
    const known = kinds.get(el);
    if (known && known[0] === key) return known[1];
    const kind = findKind(el);
    kinds.set(el, [key, kind]);
    return kind;
  };
  const findKind = (el) => {
    if (el.tagName === 'SELECT') {
      const texts = [...el.options].map((option) => option.text.trim().toLowerCase());
      if (texts.includes('2000') || [...el.options].some((option) => option.value === '2000')) return 'year';
      if (texts.filter((text) => MONTH.test(text)).length >= 6) return 'month';
      if (texts.includes('12') && !texts.includes('13')) return 'month';
      if (texts.includes('31') && el.options.length <= 33) return 'day';
      return null;
    }
    const type = (el.getAttribute('type') || 'text').toLowerCase();
    if (type === 'date') return 'iso';
    if (type !== 'text' && type !== 'number' && type !== 'tel') return null;
    const placeholder = (el.placeholder || '').toLowerCase();
    if (/^[a-z]{2,4}\W[a-z]{2,4}\W[a-z]{2,4}$/.test(placeholder)) return 'full';
    const hint = [el.name, el.id, placeholder, el.getAttribute('aria-label'), el.autocomplete, el.labels?.[0]?.textContent]
      .join(' ').toLowerCase();
    if (/bday-year|\b(yyyy|yy|aaaa|year|año|ano)\b/.test(hint)) return 'year';
    if (/bday-month|\b(mm|month|mes)\b/.test(hint)) return 'month';
    if (/bday-day|\b(dd|day|día|dia)\b/.test(hint)) return 'day';
    if (/\bbday\b|birth|\bdob\b|nacimiento/.test(hint)) return 'full';
    return null;
  };
  // Sets a value the way typing would, so pages built on frameworks notice it.
  const setValue = (el, value) => {
    const proto = el.tagName === 'SELECT' ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  };
  const pick = (select, test) => {
    const option = [...select.options].find((o) => test(o.text.trim().toLowerCase(), o.value));
    if (option) setValue(select, option.value);
    return !!option;
  };
  const fill = (el, kind) => {
    if (el.tagName === 'SELECT') {
      if (kind === 'year') return pick(el, (text, value) => text === '2000' || value === '2000');
      if (kind === 'month') return pick(el, (text) => /^(jan|ene)/.test(text) || /^0?1$/.test(text));
      return pick(el, (text) => /^0?1$/.test(text));
    }
    if (kind === 'iso') setValue(el, '2000-01-01');
    else if (kind === 'year') setValue(el, el.maxLength === 2 ? '00' : '2000');
    else if (kind === 'month' || kind === 'day') setValue(el, '01');
    else {
      let value = (el.placeholder || '').toLowerCase()
        .replace(/yyyy|aaaa/, '2000').replace(/yy|aa/, '00').replace(/mm/, '01').replace(/dd/, '01');
      if (!/^[\d./ -]+$/.test(value)) value = '01/01/2000';
      setValue(el, value);
    }
    return true;
  };
  // Hides a gate the moment it is found, then answers it once the page has loaded:
  // a gate drawn before the site's scripts have started only reloads the page when
  // answered early (seen on some sites). A gate that is the whole page is replaced by the next
  // one, so the page stays hidden until it goes.
  const answerWhenLoaded = (box, answer) => {
    let target = null;
    for (let el = box; el && el !== document.body; el = el.parentElement) {
      const position = getComputedStyle(el).position;
      if (position === 'fixed' || position === 'sticky') {
        target = el;
        break;
      }
    }
    hideBox(target || document.documentElement);
    let done = false;
    const run = () => {
      if (done) return;
      done = true;
      answer();
      // Shown again the moment the gate is gone. A gate that stays is shown after a
      // while, for the user to answer.
      const until = performance.now() + (target ? 2000 : 5000);
      const watch = () => {
        if (!box.isConnected || !box.getClientRects().length || performance.now() > until) revealAll();
        else requestAnimationFrame(watch);
      };
      requestAnimationFrame(watch);
    };
    if (document.readyState === 'complete') setTimeout(run, 100);
    else addEventListener('load', () => setTimeout(run, 100), { once: true });
    setTimeout(run, 3000);
  };

  // A gate can take a few steps (country, then age), so up to three answers per page.
  // A gate that keeps coming back after being answered means the answer does not stick
  // (the site reloads into it again), so after two answered loads within a minute it
  // is left for the user. The count lives in this tab's session storage, which goes
  // when Fermata closes.
  const AGE_KEY = 'fermata-age-answered';
  const answeredLoads = () => {
    try {
      const [count, since] = (sessionStorage.getItem(AGE_KEY) || '0:0').split(':').map(Number);
      return Date.now() - since < 60000 ? [count, since] : [0, Date.now()];
    } catch {
      return [0, Date.now()];
    }
  };
  let ageSteps = 0;
  const answerAges = FERMATA_AGE_GATES;
  let ageDone = !answerAges;
  // Pages a site switches to without loading (Twitch channels) cannot loop.
  let inPage = false;
  const answered = (target) => {
    clicked.add(target);
    if (ageSteps === 0 && !inPage) {
      const [count, since] = answeredLoads();
      try {
        sessionStorage.setItem(AGE_KEY, count + 1 + ':' + since);
      } catch {}
    }
    ageSteps += 1;
    ageDone = ageSteps >= 3;
  };
  function answerAgeGate() {
    if (ageDone || acted || !document.body) return false;
    if (ageSteps === 0 && !inPage && answeredLoads()[0] >= 2) {
      ageDone = true;
      return false;
    }
    // A birth-date form.
    const fields = [...document.querySelectorAll('select,input')].filter((el) => dateKind(el) && visible(el));
    if (fields.length) {
      let box = fields[0].parentElement;
      for (let depth = 0; box && box !== document.body && depth < 10; depth += 1, box = box.parentElement) {
        if (fields.every((field) => box.contains(field)) && AGE.test(box.textContent.slice(0, 20000))) break;
      }
      if (!box || box === document.body) return false;
      // Only the date, plus perhaps a country or language list: a sign-up form also asks
      // for a name, an email or a password.
      for (const el of box.querySelectorAll('input,textarea')) {
        const type = (el.getAttribute('type') || 'text').toLowerCase();
        if (fields.includes(el) || !visible(el)) continue;
        if (el.tagName === 'INPUT' && ['hidden', 'checkbox', 'submit', 'button', 'image', 'reset'].includes(type)) continue;
        return false;
      }
      const parts = fields.map(dateKind);
      if (!parts.some((kind) => kind === 'year' || kind === 'iso' || kind === 'full')) return false;
      const buttons = [...box.querySelectorAll(BUTTONS)].filter(visible);
      const plain = buttons.filter((button) => button.tagName !== 'A');
      const says = (button, pattern) => quickLabel(button).split(/\s+[-–|]\s+/).some((piece) => pattern.test(piece));
      const submit = buttons.find((button) => says(button, SUBMIT) || says(button, YES)) || (plain.length === 1 ? plain[0] : null);
      if (submit && clicked.has(submit)) return false;
      const last = fields[fields.length - 1];
      answered(submit || last);
      answerWhenLoaded(box, () => {
        // Filled now, not earlier: a site starting up may reset its fields.
        fields.forEach((field, i) => fill(field, parts[i]));
        // A country or language list left empty is set to the United States. Styled
        // lists often hide the real one underneath, so hidden ones count too.
        for (const select of box.querySelectorAll('select')) {
          if (fields.includes(select) || select.value) continue;
          pick(select, (text) => /^(united states|usa\b|us\b|u\.s\.|estados unidos)/.test(text)) ||
            pick(select, (text, value) => value !== '');
        }
        if (submit) {
          submit.click();
        } else {
          // No button: such gates go on by themselves once the date is typed, or on
          // Enter. The form is never submitted directly: on a page that is no gate (a
          // Cloudflare check), that reloads the page.
          for (const type of ['keydown', 'keyup']) {
            last.dispatchEvent(new KeyboardEvent(type, { key: 'Enter', code: 'Enter', keyCode: 13, bubbles: true }));
          }
        }
      });
      return true;
    }
    // An "Are you 18?" question.
    for (const button of document.querySelectorAll(BUTTONS)) {
      // "I am 18 or older - Enter" is read part by part.
      const text = quickLabel(button);
      if (clicked.has(button) || text.length > 60 || !text.split(/\s+[-–|]\s+/).some((piece) => YES.test(piece))) continue;
      if (!visible(button)) continue;
      let box = button.parentElement;
      for (let depth = 0; box && box !== document.body && depth < 10; depth += 1, box = box.parentElement) {
        if (box.textContent.length > 20000) box = document.body;
        if (box === document.body || AGE.test(box.textContent)) break;
      }
      if (!box || box === document.body) continue;
      if (box.querySelector('input:not([type=hidden]):not([type=checkbox]):not([type=submit]):not([type=button]),textarea')) continue;
      if ([...box.querySelectorAll(BUTTONS)].filter(visible).length > 8) continue;
      answered(button);
      answerWhenLoaded(box, () => button.click());
      return true;
    }
    return false;
  }
  // Once a page mentions checking age, it is looked at just before frames are drawn:
  // after each change, and every tenth frame for gates that are only revealed, until
  // 30 frames pass without a change. At most 60 looks per page.
  let ageFrames = 0;
  let ageQueued = false;
  let ageChanged = false;
  let ageLooks = 0;
  const ageFrame = () => {
    ageQueued = false;
    if (!watching || ageDone || acted) return;
    ageFrames -= 1;
    if ((ageChanged || ageFrames % 10 === 0) && ageLooks < 60) {
      ageChanged = false;
      ageLooks += 1;
      if (answerAgeGate()) return;
    }
    if (ageFrames > 0) {
      ageQueued = true;
      requestAnimationFrame(ageFrame);
    }
  };
  const suspectAge = () => {
    ageFrames = 30;
    ageChanged = true;
    if (ageQueued || ageDone || acted || !watching) return;
    ageQueued = true;
    requestAnimationFrame(ageFrame);
  };

  // Code and styles are not page text: a script that mentions "birthdate" is no gate.
  const CODE = /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE)$/;
  const WORDS = /reject|decline|refuse|deny|disagree|necessary|essential|required|without|consent|rechazar|necesarias|denegar|sin aceptar/i;
  const watcher = new MutationObserver((records) => {
    if (clicks >= 3) return stopWatching();
    for (const record of records) {
      for (const node of record.addedNodes) {
        if (!node.isConnected) continue;
        if (node.nodeType === 3) {
          if (CODE.test(node.parentElement?.tagName)) continue;
          if (!ageDone && (ageQueued || AGE.test(node.data))) suspectAge();
          // Text inside a button, or in an element a button names as its label.
          const parent = WORDS.test(node.data) && node.parentElement;
          const button = parent && (parent.closest(BUTTONS) ||
            (parent.id && document.querySelector('[aria-labelledby~="' + CSS.escape(parent.id) + '"]')));
          if (button && refuse(button, true)) return;
          continue;
        }
        if (node.nodeType !== 1 || CODE.test(node.tagName)) continue;
        const text = node.textContent;
        if (!ageDone && (ageQueued || AGE.test(text))) suspectAge();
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
  };

  // Dialogs stay until answered, so a few checks find them without reacting to every
  // change on the page: at load, then 1, 3 and 8 seconds later.
  const check = (seconds) => {
    // Raw text is cheap but includes code; the rendered text confirms it.
    if (document.body && !ageDone && !acted && AGE.test(document.body.textContent) && AGE.test(document.body.innerText)) answerAgeGate();
    if (document.body && clicks < 3 && scan(document)) {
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
  // gets the same 10 seconds of watching for each new page. Only age gates start over:
  // a cookie banner, once answered, does not come back.
  let path = location.pathname;
  window.navigation?.addEventListener('currententrychange', () => {
    if (location.pathname === path || !document.body) return;
    path = location.pathname;
    inPage = true;
    acted = false;
    listenForUser();
    ageSteps = 0;
    ageDone = !answerAges;
    ageLooks = 0;
    if (!watching) {
      watching = true;
      watcher.observe(document, { childList: true, subtree: true });
    }
    clearTimeout(stopTimer);
    stopTimer = setTimeout(stopWatching, 10000);
    for (const seconds of [1, 3, 8]) setTimeout(() => check(seconds), seconds * 1000);
  });
})();
