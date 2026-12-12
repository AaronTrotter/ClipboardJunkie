// The chooser: the history, newest first. Pick one to paste it into the window you came from.

const itemsEl = $('items');
const searchEl = $('search');
const detailEl = $('detail');
const modeEl = $('mode');

let items = [];
let selected = 0;
let kind = 'all';
let plain = false;
let more = true;
let loading = false;
let detailFor = null;
let revealed = new Set();

async function load(reset = true) {
  if (loading) return;
  loading = true;
  try {
    const offset = reset ? 0 : items.filter((i) => i.id > 0).length;
    const page = await invoke('list', { query: searchEl.value.trim(), kind, offset });
    more = page.filter((i) => i.id > 0).length >= 150;
    items = reset ? page : items.concat(page);
    if (reset) selected = Math.min(selected, Math.max(0, items.length - 1));
    render();
  } finally {
    loading = false;
  }
}

function kindBox(item) {
  const box = el('span', `kind ${item.secret ? 'secret' : item.kind}`);
  if (item.thumb) {
    const img = new Image();
    img.alt = '';
    img.src = item.thumb;
    box.append(img);
  } else {
    box.textContent = item.secret ? '🔒' : item.kind === 'files' ? 'FILE' : item.kind === 'image' ? 'IMG' : 'Aa';
  }
  return box;
}

function previewText(item) {
  if (item.kind === 'files') return item.files.map((f) => f.split('\\').pop()).join(', ');
  if (item.kind === 'image' && !item.preview) return 'Picture';
  return item.preview.replace(/\s+$/, '') || '(empty)';
}

function metaLine(item) {
  const meta = el('div', 'meta');
  if (item.expires != null) {
    const left = item.expires ? Math.max(0, Math.ceil((item.expires - Date.now()) / 60000)) : null;
    meta.append(el('span', 'tag temp', left == null ? 'waiting for you' : `temporary, ${left} min left`));
  } else if (item.secret) {
    meta.append(el('span', 'tag', 'sensitive'));
  }
  const bits = [item.source?.replace(/\.exe$/i, ''), ago(item.used)];
  if (item.kind === 'text' && item.chars > 400) bits.push(`${item.chars.toLocaleString()} chars`);
  if (item.kind === 'files') bits.push(`${item.files.length} file${item.files.length === 1 ? '' : 's'}`);
  meta.append(bits.filter(Boolean).join(' · '));
  meta.title = item.secret ?? '';
  return meta;
}

function row(item, i) {
  const r = el('div', `item${i === selected ? ' selected' : ''}${item.pinned ? ' pinned' : ''}`);
  r.dataset.index = i;
  r.append(el('span', 'num', i < 9 ? String(i + 1) : ''));
  r.append(kindBox(item));
  const body = el('div', 'body');
  const text = el('div', `preview${/[{};=<>]/.test(item.preview) ? ' mono' : ''}`, previewText(item));
  body.append(text, metaLine(item));
  r.append(body);
  const actions = el('div', 'actions');
  const pin = el('button', 'pin', item.pinned ? '★' : '☆');
  pin.title = item.pinned ? 'Unpin' : 'Pin: never forget this one';
  pin.onclick = (e) => { e.stopPropagation(); togglePin(item); };
  const del = el('button', '', '✕');
  del.title = 'Remove from history';
  del.onclick = (e) => { e.stopPropagation(); remove(item); };
  actions.append(pin, del);
  r.append(actions);
  r.onclick = (e) => { selected = i; pick(e.shiftKey, primary(e) ? false : undefined); };
  r.onmousemove = () => { if (selected !== i) { selected = i; highlight(); } };
  return r;
}

function render() {
  itemsEl.replaceChildren();
  if (!items.length) {
    itemsEl.append(el('div', 'empty', searchEl.value ? 'Nothing matches.' : 'Nothing copied yet. Copy something and it shows up here.'));
    detailEl.hidden = true;
    return;
  }
  items.forEach((item, i) => itemsEl.append(row(item, i)));
  highlight();
}

function highlight() {
  itemsEl.querySelectorAll('.item').forEach((r) => r.classList.toggle('selected', Number(r.dataset.index) === selected));
  itemsEl.querySelector('.item.selected')?.scrollIntoView({ block: 'nearest' });
  showDetail();
}

let detailTimer;
function showDetail() {
  clearTimeout(detailTimer);
  detailTimer = setTimeout(async () => {
    const item = items[selected];
    if (!item) return;
    const reveal = revealed.has(item.id);
    const key = `${item.id}:${reveal}`;
    if (detailFor === key) return;
    detailFor = key;
    const d = await invoke('detail', { id: item.id, reveal });
    if (!d || items[selected]?.id !== item.id) return;
    detailEl.replaceChildren();
    if (d.image) {
      const img = new Image();
      img.src = d.image;
      detailEl.append(img);
    }
    if (d.files.length) {
      const ul = el('ul');
      d.files.forEach((f) => ul.append(el('li', '', f)));
      detailEl.append(ul);
    } else if (d.text && !(d.image && !d.text.trim())) {
      detailEl.append(el('pre', '', d.text));
    }
    if (d.links.length) {
      const ul = el('ul', 'links');
      d.links.forEach(([text, url]) => {
        const li = el('li');
        if (text && text !== url) li.append(el('span', '', text), ' ');
        li.append(el('span', 'url', url));
        ul.append(li);
      });
      detailEl.append(el('div', 'links-title', `${d.links.length} link${d.links.length === 1 ? '' : 's'}`), ul);
    }
    if (item.secret && !reveal) {
      const b = el('button', '', 'Show');
      b.onclick = () => { revealed.add(item.id); detailFor = null; showDetail(); };
      detailEl.append(b);
    }
    detailEl.hidden = !detailEl.childElementCount;
  }, 60);
}

async function pick(asPlain, paste) {
  const item = items[selected];
  if (!item) return;
  try {
    await invoke('pick', { id: item.id, plain: asPlain || plain, paste });
  } catch (e) {
    alert(e);
  }
}

async function remove(item) {
  await invoke('remove', { id: item.id });
  detailFor = null;
  await load();
}

async function togglePin(item) {
  await invoke('pin', { id: item.id, pinned: !item.pinned });
  await load();
}

function setKind(k) {
  kind = k;
  document.querySelectorAll('.tab').forEach((t) => t.classList.toggle('on', t.dataset.kind === k));
  selected = 0;
  detailFor = null;
  load();
}

document.querySelectorAll('.tab').forEach((t) => (t.onclick = () => { setKind(t.dataset.kind); searchEl.focus(); }));

let searchTimer;
searchEl.addEventListener('input', () => {
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => { selected = 0; detailFor = null; load(); }, 120);
});

itemsEl.addEventListener('scroll', () => {
  if (more && itemsEl.scrollTop + itemsEl.clientHeight > itemsEl.scrollHeight - 300) load(false);
});

window.addEventListener('keydown', (e) => {
  const n = items.length;
  if (e.key === 'Escape') {
    if (searchEl.value) { searchEl.value = ''; load(); } else invoke('hide_chooser');
  } else if (e.key === 'ArrowDown') {
    e.preventDefault();
    selected = Math.min(n - 1, selected + 1);
    highlight();
  } else if (e.key === 'ArrowUp') {
    e.preventDefault();
    selected = Math.max(0, selected - 1);
    highlight();
  } else if (e.key === 'PageDown' || e.key === 'PageUp') {
    e.preventDefault();
    selected = Math.max(0, Math.min(n - 1, selected + (e.key === 'PageDown' ? 8 : -8)));
    highlight();
  } else if (e.key === 'Enter') {
    e.preventDefault();
    pick(e.shiftKey, primary(e) ? false : undefined);
  } else if ((e.key === 'Delete' || (isMac && e.metaKey && e.key === 'Backspace')) && (document.activeElement !== searchEl || !searchEl.value)) {
    e.preventDefault();
    if (items[selected]) remove(items[selected]);
  } else if (primary(e) && e.key.toLowerCase() === 'p') {
    e.preventDefault();
    if (items[selected]) togglePin(items[selected]);
  } else if (e.key === 'Tab') {
    e.preventDefault();
    const kinds = ['all', 'text', 'image', 'files', 'pinned'];
    setKind(kinds[(kinds.indexOf(kind) + (e.shiftKey ? kinds.length - 1 : 1)) % kinds.length]);
  } else if (e.altKey && /^(Digit|Numpad)[1-9]$/.test(e.code)) {
    // Alt+1..9 (Option+1..9) pastes that row straight away; the key code, because Option changes the character on a Mac
    e.preventDefault();
    const i = Number(e.code.slice(-1)) - 1;
    if (i < n) { selected = i; pick(e.shiftKey); }
  }
});

$('settings').onclick = () => invoke('open_settings');

listen('chooser-shown', (e) => {
  plain = !!e.payload;
  modeEl.hidden = !plain;
  searchEl.value = '';
  selected = 0;
  detailFor = null;
  revealed = new Set();
  if (kind !== 'all') setKind('all'); else load();
  searchEl.focus();
});
listen('history-changed', () => { if (document.visibilityState === 'visible') load(); });

load();
