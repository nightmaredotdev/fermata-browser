(() => {
  const host = location.hostname;
  if (!/(^|\.)youtube(-nocookie)?\.com$/.test(host)) return;

  // With no theme cookie YouTube serves its light page, then sets the cookie and
  // reloads in dark a second later: a white flash on the first visit of every session,
  // since Still deletes cookies on close. The same cookie is set here before anything
  // is drawn, and the page reloads straight into dark. Once per tab, so it never loops.
  if (
    host === 'www.youtube.com' &&
    window === window.top &&
    !/(^|;\s*)PREF=/.test(document.cookie) &&
    matchMedia('(prefers-color-scheme: dark)').matches
  ) {
    try {
      if (!sessionStorage.getItem('still-yt-theme')) {
        sessionStorage.setItem('still-yt-theme', '1');
        document.cookie = 'PREF=f6=40000000; domain=.youtube.com; path=/; secure';
        if (/(^|;\s*)PREF=/.test(document.cookie)) {
          location.replace(location.href);
          return;
        }
      }
    } catch {}
  }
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

  // Fallback for ads that still play: hidden by the style below from their first frame,
  // muted as soon as they start, then jumped to their end and skipped.
  let mutedByStill = false;
  const answerAd = (event) => {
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
  };
  for (const type of ['loadedmetadata', 'play', 'playing', 'timeupdate']) document.addEventListener(type, answerAd, true);

  const style = document.createElement('style');
  style.textContent = '#masthead-ad,#player-ads,ytd-ad-slot-renderer,ytd-in-feed-ad-layout-renderer,ytd-banner-promo-renderer,ytd-promoted-sparkles-web-renderer,ytd-promoted-video-renderer,ytd-display-ad-renderer,ytd-companion-slot-renderer,ytd-statement-banner-renderer,.ytp-ad-overlay-container,ytd-rich-item-renderer:has(ytd-ad-slot-renderer),ytd-rich-section-renderer:has(ytd-feed-nudge-renderer){display:none!important}' +
    '.ad-showing video,.ad-showing .ytp-ad-module,.ad-showing .ytp-ad-player-overlay-layout{opacity:0!important}';
  attach(style);
})();
