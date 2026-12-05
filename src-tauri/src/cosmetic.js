(() => {
  // Per-site ad slots that domain blocking cannot reach, such as ads re-inserted by
  // ad-recovery services. Never hide small "bait" elements: sites check those to detect
  // blockers.
  const RULES = {
    'gamebanana.com': '.AdTagModule'
  };
  const host = location.hostname;
  let css = '';
  for (const site in RULES) {
    if (host === site || host.endsWith('.' + site)) css += RULES[site] + '{display:none!important}';
  }
  if (!css) return;
  const style = document.createElement('style');
  style.textContent = css;
  const attach = () => document.documentElement.append(style);
  if (document.documentElement) return attach();
  new MutationObserver((_, observer) => {
    if (!document.documentElement) return;
    observer.disconnect();
    attach();
  }).observe(document, { childList: true });
})();
