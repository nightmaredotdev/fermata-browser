// Runs in Still's own isolated world ("still-copy"), which pages cannot see or reach.
// A copy made with Ctrl+C (or Ctrl+Insert), or with Still's "Copy" menu item, is
// cancelled before the engine writes it, and kept here: Still collects it right after
// and writes it to the clipboard itself, marked to stay out of Windows' clipboard
// history and cloud sync (see clipboard.rs). Other copies (a page's own copy button,
// a cut, a password field) the engine writes, and Still takes them over.
var stillCopy = null;
// When a copy key was pressed (or Still's menu item chosen); a copy within a second of
// it is Still's to collect.
var stillArmed = 0;
addEventListener(
  'keydown',
  (event) => {
    const key = event.key.toLowerCase();
    if (event.ctrlKey && !event.altKey && (key === 'c' || key === 'insert')) {
      stillArmed = Date.now();
    }
  },
  true,
);
addEventListener('copy', (event) => {
  const data = event.clipboardData;
  if (!data || Date.now() - stillArmed > 1000) {
    return;
  }
  stillArmed = 0;
  let text = '';
  let html = '';
  if (event.defaultPrevented) {
    // The page chose what is copied.
    text = data.getData('text/plain');
    html = data.getData('text/html');
  } else {
    const field = document.activeElement;
    if (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) {
      if (field.type === 'password') {
        return;
      }
      try {
        text = field.value.slice(field.selectionStart ?? 0, field.selectionEnd ?? 0);
      } catch {
        return;
      }
    } else {
      const selection = getSelection();
      if (!selection || selection.isCollapsed) {
        return;
      }
      text = selection.toString();
      const box = document.createElement('div');
      for (let index = 0; index < selection.rangeCount; index++) {
        box.append(selection.getRangeAt(index).cloneContents());
      }
      html = box.innerHTML;
    }
  }
  if (!text && !html) {
    return;
  }
  event.preventDefault();
  data.clearData();
  stillCopy = JSON.stringify({ text, html });
});
