// Runs in Fermata's own isolated world (with copy.js), which pages cannot see or reach.
// Notes the text fields the user types into, so a tab whose page still holds typed
// text is never put to sleep (which closes the page) while in the background (see
// browser::sync_views). Search boxes do not count: their text is usually what was
// already searched for.
var fermataTyped = new Set();
const TEXT_FIELDS =
  'textarea,input:not([type]),input[type=text],input[type=email],input[type=url],input[type=tel],input[type=number],input[type=password]';
const SEARCH = /search|query|buscar|busca/i;
const isSearch = (field) =>
  field.type === 'search' ||
  field.closest('[role=search],form[role=search]') !== null ||
  SEARCH.test(
    [field.name, field.id, field.getAttribute('aria-label'), field.placeholder].join(' '),
  );
addEventListener(
  'input',
  (event) => {
    const field = event.composedPath()[0];
    if (!event.isTrusted || !(field instanceof Element)) {
      return;
    }
    if (field.isContentEditable || (field.matches(TEXT_FIELDS) && !isSearch(field))) {
      fermataTyped.add(field);
    }
  },
  true,
);
// Whether a field typed into still holds text other than what the page put there.
var fermataHasTyped = () => {
  for (const field of fermataTyped) {
    if (!field.isConnected) {
      fermataTyped.delete(field);
      continue;
    }
    const text = field.isContentEditable ? field.innerText : field.value;
    const initial = field.isContentEditable ? '' : field.defaultValue;
    if (text.trim() !== '' && text !== initial) {
      return true;
    }
  }
  return false;
};
