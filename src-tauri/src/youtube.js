(() => {
  const host = location.hostname;
  if (!/(^|\.)youtube(-nocookie)?\.com$/.test(host)) return;
  // Scripts run before <html> exists, so styles are attached once it does.
  const attach = (node) => {
    if (document.documentElement) return document.documentElement.append(node);
    new MutationObserver((_, observer) => {
      if (!document.documentElement) return;
      observer.disconnect();
      document.documentElement.append(node);
    }).observe(document, { childList: true });
  };

  // The player schedules ads from these fields of its data; without them it plays none.
  const AD_KEYS = ['adPlacements', 'adSlots', 'playerAds', 'adBreakHeartbeatParams'];
  const prune = (data) => {
    if (data && typeof data === 'object') {
      for (const key of AD_KEYS) if (key in data) delete data[key];
      if (data.playerResponse) prune(data.playerResponse);
    }
    return data;
  };
  const parse = JSON.parse;
  JSON.parse = function (...args) { return prune(parse.apply(this, args)); };
  const json = Response.prototype.json;
  Response.prototype.json = function () { return json.call(this).then(prune); };
  let initial;
  Object.defineProperty(window, 'ytInitialPlayerResponse', {
    configurable: true,
    get: () => initial,
    set: (value) => { initial = prune(value); }
  });

  // Fallback for ads that still play: mute, jump to their end and press Skip.
  let mutedByStill = false;
  document.addEventListener('timeupdate', (event) => {
    const video = event.target;
    const player = video.closest?.('.html5-video-player');
    if (!player) return;
    if (player.classList.contains('ad-showing')) {
      if (!video.muted) { video.muted = true; mutedByStill = true; }
      if (Number.isFinite(video.duration)) video.currentTime = video.duration;
      player.querySelector('.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern')?.click();
    } else if (mutedByStill) {
      video.muted = false;
      mutedByStill = false;
    }
  }, true);

  const style = document.createElement('style');
  style.textContent = '#masthead-ad,#player-ads,ytd-ad-slot-renderer,ytd-in-feed-ad-layout-renderer,ytd-banner-promo-renderer,ytd-promoted-sparkles-web-renderer,ytd-promoted-video-renderer,ytd-display-ad-renderer,ytd-companion-slot-renderer,ytd-statement-banner-renderer,.ytp-ad-overlay-container,ytd-rich-item-renderer:has(ytd-ad-slot-renderer){display:none!important}';
  attach(style);
})();
