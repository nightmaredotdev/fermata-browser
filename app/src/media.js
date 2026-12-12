(() => {
  // Remembers which media actions the page handles (previous and next track, seeking),
  // so the picture-in-picture player can offer them and call them. Fermata asks through an
  // event whose name is chosen anew every session, so pages never see the request.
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
