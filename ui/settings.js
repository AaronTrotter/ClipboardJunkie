// Settings: every field in settings.json has an input with the same id.

const numbers = ['max_items', 'max_age_days', 'image_budget_mb', 'max_item_mb', 'temp_minutes', 'toast_seconds'];
const checks = ['paused', 'detect_patterns', 'clear_clipboard_on_expiry', 'paste_on_pick'];
const texts = ['sensitive', 'toast_default', 'chooser_shortcut', 'plain_shortcut'];

let current = null;

function showError(msg) {
  $('error').textContent = msg || '';
  $('error').hidden = !msg;
}

function fill(view) {
  current = view.settings;
  numbers.forEach((k) => ($(k).value = current[k]));
  checks.forEach((k) => ($(k).checked = current[k]));
  texts.forEach((k) => ($(k).value = current[k]));
  $('ignore_apps').value = current.ignore_apps.join('\n');
  $('autostart').checked = view.autostart;
  $('data_file').textContent = view.data_file;
  $('rebuild').hidden = !view.rebuild;
  const s = view.stats;
  const stats = $('stats');
  stats.replaceChildren();
  if (s) {
    const stat = (big, small) => { const d = el('div', 'stat'); d.append(el('b', '', big), el('span', '', small)); stats.append(d); };
    stat(s.items.toLocaleString(), 'items');
    stat(s.images.toLocaleString(), `pictures, ${bytes(s.image_bytes)}`);
    stat(s.pinned.toLocaleString(), 'pinned');
    stat(bytes(s.file_bytes), 'on disk');
    stat(s.oldest ? ago(s.oldest) : 'none', 'oldest');
  }
  showError(view.shortcut_error);
}

function read() {
  const s = { ...current };
  numbers.forEach((k) => (s[k] = Math.max(0, parseInt($(k).value, 10) || 0)));
  checks.forEach((k) => (s[k] = $(k).checked));
  texts.forEach((k) => (s[k] = $(k).value.trim()));
  s.ignore_apps = $('ignore_apps').value.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  return s;
}

async function refresh() {
  fill(await invoke('get_settings'));
}

$('save').onclick = async () => {
  try {
    fill(await invoke('save_settings', { new: read() }));
    $('saved').textContent = 'Saved';
    setTimeout(() => ($('saved').textContent = ''), 1800);
  } catch (e) {
    showError(String(e));
  }
};
$('close').onclick = () => invoke('hide_window');
$('folder').onclick = () => invoke('open_data_folder');
$('rebuild').onclick = () => invoke('rebuild');
$('autostart').onchange = async (e) => {
  try { await invoke('autostart', { on: e.target.checked }); } catch (err) { showError(String(err)); }
  refresh();
};
$('clear').onclick = async () => {
  if (!confirm('Remove every item except pinned ones? This cannot be undone.')) return;
  const n = await invoke('clear_history');
  $('saved').textContent = `Removed ${n.toLocaleString()} items`;
  refresh();
};

listen('settings-shown', refresh);
refresh();
