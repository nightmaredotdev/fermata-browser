// "No referrer to other sites": the page asks for its address to be sent only to its
// own site (the referrer policy pages can set themselves), so links, frames, images
// and scripts' requests to other sites carry no Referer and the next page sees no
// document.referrer. A policy the page sets itself later still wins.
(() => {
  if (location.protocol !== 'https:' && location.protocol !== 'http:') return;
  // YouTube's own pages are left alone: its player fetches video from other domains.
  if (/(^|\.)youtube(-nocookie)?\.com$/.test(location.hostname)) return;
  const meta = document.createElement('meta');
  meta.name = 'referrer';
  meta.content = 'same-origin';
  // Scripts run before <html> exists, so the policy is added once it does.
  const add = () => document.documentElement && (document.documentElement.prepend(meta), true);
  if (!add()) {
    new MutationObserver((_, observer) => add() && observer.disconnect()).observe(document, { childList: true });
  }
  // YouTube's embedded player refuses to play without knowing the site it is on, so
  // its frames keep the usual policy (the site, never the page's address). A frame
  // that started loading before this ran loads again with it.
  const PLAYER = /^https:\/\/(www\.)?youtube(-nocookie)?\.com\/embed\//;
  const USUAL = 'strict-origin-when-cross-origin';
  const player = (frame) => {
    if (frame.referrerPolicy === USUAL || !PLAYER.test(frame.src)) return;
    frame.referrerPolicy = USUAL;
    frame.src = frame.src;
  };
  new MutationObserver((records) => {
    for (const record of records) {
      if (record.type === 'attributes') player(record.target);
      for (const node of record.addedNodes) {
        if (node.tagName === 'IFRAME') player(node);
        else if (node.querySelectorAll) node.querySelectorAll('iframe').forEach(player);
      }
    }
  }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ['src'] });
})();
