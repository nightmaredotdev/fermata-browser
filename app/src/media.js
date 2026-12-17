(() => {
  // Remembers which media actions the page handles (previous and next track, seeking),
  // so the picture-in-picture player can offer them and call them. Fermata asks through an
  // event whose name is chosen anew every session, so pages do not run into it by chance;
  // a page that watches every event could still see it, but would learn only that it runs
  // in Fermata, and could change only what its own player shows (its title, buttons and
  // position), which it sets itself anyway.
  const session = navigator.mediaSession;
  if (!session || window !== window.top) return;
  const handlers = new Map();
  const set = MediaSession.prototype.setActionHandler;
  MediaSession.prototype.setActionHandler = function (action, handler) {
    if (this === session) {
      if (handler) handlers.set(action, handler);
      else handlers.delete(action);
    }
    return set.call(this, action, handler);
  };
  addEventListener('FERMATA_MEDIA_EVENT', (event) => {
    const ask = event.detail;
    const handler = ask.run && handlers.get(ask.run);
    if (handler) {
      try {
        handler({ action: ask.run, seekTime: ask.seekTime });
        ask.done = true;
      } catch {}
    }
    ask.actions = [...handlers.keys()];
  });
})();
