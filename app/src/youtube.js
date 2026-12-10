(() => {
  // With no theme cookie YouTube serves its light page, then sets the cookie and
  // reloads in dark a second later: a white flash on the first visit of every session,
  // since Fermata deletes cookies on close. The same cookie is set here before anything
  // is drawn, and the page reloads straight into dark. Once per tab, so it never loops.
  // (Its ads are removed by uBlock Origin Lite.)
  if (
    location.hostname === 'www.youtube.com' &&
    window === window.top &&
    !/(^|;\s*)PREF=/.test(document.cookie) &&
    matchMedia('(prefers-color-scheme: dark)').matches
  ) {
    try {
      if (!sessionStorage.getItem('fermata-yt-theme')) {
        sessionStorage.setItem('fermata-yt-theme', '1');
        document.cookie = 'PREF=f6=40000000; domain=.youtube.com; path=/; secure';
        if (/(^|;\s*)PREF=/.test(document.cookie)) location.replace(location.href);
      }
    } catch {}
  }
})();
