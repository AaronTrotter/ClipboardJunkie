// Stands in for window.__TAURI__ so the pages in ui/ render in a plain browser with a made-up history.
// Used only by make-screenshots.py for the README pictures. Nothing here is real data.
(() => {
  const now = Date.now();
  const min = 60 * 1000;
  const hour = 60 * min;
  const day = 24 * hour;

  const svg = (a, b, shape) =>
    'data:image/svg+xml,' + encodeURIComponent(
      `<svg xmlns="http://www.w3.org/2000/svg" width="320" height="200"><defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1">` +
      `<stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs>` +
      `<rect width="320" height="200" fill="url(#g)"/>${shape}</svg>`);
  const sunset = svg('#ff9a5a', '#5a2d82', '<circle cx="160" cy="130" r="46" fill="#ffd36e"/><rect y="150" width="320" height="50" fill="#2b1840"/>');
  const chart = svg('#1f2a3a', '#16202c',
    '<rect x="40" y="110" width="40" height="60" fill="#4cc2ff"/><rect x="100" y="80" width="40" height="90" fill="#4cc2ff"/>' +
    '<rect x="160" y="50" width="40" height="120" fill="#7ee0a3"/><rect x="220" y="95" width="40" height="75" fill="#4cc2ff"/>');

  const items = [
    { id: 101, kind: 'text', preview: 'Moved the design review to Thursday 3pm, room 4B. Bring the new mockups!', source: 'OUTLOOK.EXE', used: now - 20 * 1000,
      text: 'Moved the design review to Thursday 3pm, room 4B. Bring the new mockups!' },
    { id: -1, kind: 'text', preview: 'ghp_••••••••••••••••••••••••••••7Qx2', source: 'Code.exe', used: now - 2 * min,
      secret: 'a GitHub token', expires: now + 4 * min + 10 * 1000 },
    { id: 102, kind: 'image', preview: '', source: 'SnippingTool.exe', used: now - 6 * min, thumb: sunset, image: sunset },
    { id: 103, kind: 'text', preview: 'const total = cart.items.reduce((sum, i) => sum + i.price * i.qty, 0);', source: 'Code.exe', used: now - 14 * min,
      text: 'const total = cart.items.reduce((sum, i) => sum + i.price * i.qty, 0);' },
    { id: 104, kind: 'files', preview: '', source: 'explorer.exe', used: now - 40 * min,
      files: ['C:\\Users\\sam\\Documents\\Invoice-1042.pdf', 'C:\\Users\\sam\\Documents\\Receipt-1042.pdf', 'C:\\Users\\sam\\Pictures\\logo.svg'] },
    { id: 105, kind: 'text', preview: 'Getting started guide', source: 'msedge.exe', used: now - 2 * hour, pinned: true,
      text: 'Getting started guide', links: [['Getting started guide', 'https://example.com/docs/getting-started']] },
    { id: 106, kind: 'text', preview: '221B Example Street, Springfield, 90210', source: 'WINWORD.EXE', used: now - 5 * hour, pinned: true,
      text: '221B Example Street, Springfield, 90210' },
    { id: 111, kind: 'text', preview: 'Hi Sam, invoice 1042 is attached. Payment is due by the 20th, thanks!', source: 'OUTLOOK.EXE', used: now - 3 * hour },
    { id: 112, kind: 'text', preview: 'INV-1042\tAcme Studio\t1,250.00\tdue 20 Dec', source: 'EXCEL.EXE', used: now - 20 * hour },
    { id: 107, kind: 'image', preview: '', source: 'EXCEL.EXE', used: now - day, thumb: chart, image: chart },
    { id: 108, kind: 'text', preview: 'SELECT name, email FROM customers WHERE signed_up > now() - interval \'30 days\';', source: 'ssms.exe', used: now - 2 * day,
      text: 'SELECT name, email FROM customers WHERE signed_up > now() - interval \'30 days\';' },
    { id: 109, kind: 'text', preview: 'Chapter 3. The lighthouse keeper had not seen a ship in eleven days, and the radio had been quiet for longer than that. Each morning he climbed the stairs, wound the clock and wrote the same line in the log...',
      chars: 1840, source: 'WINWORD.EXE', used: now - 3 * day },
    { id: 110, kind: 'text', preview: 'npm run build && npm run deploy -- --env staging', source: 'WindowsTerminal.exe', used: now - 6 * day },
  ].map((i) => ({ chars: i.preview.length, files: [], pinned: false, thumb: null, secret: null, expires: null, created: i.used, ...i }));

  const settings = {
    max_items: 0, max_age_days: 0, image_budget_mb: 2048, max_item_mb: 64, sensitive: 'ask', temp_minutes: 5,
    toast_seconds: 12, toast_default: 'temporary', clear_clipboard_on_expiry: true, detect_patterns: true,
    ignore_apps: ['KeePassXC.exe', 'mstsc.exe'], chooser_shortcut: 'Ctrl+Alt+V', plain_shortcut: 'Ctrl+Alt+Shift+V',
    paste_on_pick: true, paused: false, autostart_set: true,
  };

  const commands = {
    list({ query, kind }) {
      const q = query.toLowerCase();
      return items.filter((i) =>
        (kind === 'all' || (kind === 'pinned' ? i.pinned : i.kind === kind)) &&
        (!q || (i.preview + ' ' + i.files.join(' ') + ' ' + (i.source || '')).toLowerCase().includes(q)));
    },
    detail({ id }) {
      const i = items.find((x) => x.id === id);
      return { text: i.text ?? i.preview, image: i.image ?? null, files: i.files, links: i.links ?? [] };
    },
    get_settings: () => ({
      settings, autostart: true, rebuild: false, shortcut_error: null,
      data_file: '%APPDATA%\\com.shadertech.clipboardjunkie\\history.db',
      stats: { items: 12480, images: 913, image_bytes: 1.31 * 1024 ** 3, pinned: 27, file_bytes: 1.62 * 1024 ** 3, oldest: now - 400 * day },
    }),
  };

  const handlers = {};
  window.__TAURI__ = {
    core: { invoke: async (cmd, args) => (commands[cmd] ? commands[cmd](args || {}) : null) },
    event: { listen: async (name, fn) => { handlers[name] = fn; } },
  };

  const params = new URLSearchParams(location.hash.slice(1));
  // The window size the app gives this page (headless Edge cannot make one this small).
  document.documentElement.style.width = `${params.get('w')}px`;
  document.documentElement.style.height = `${params.get('h')}px`;
  // This script runs just before the page's own, so the search box exists already.
  if (params.get('q') && document.getElementById('search')) document.getElementById('search').value = params.get('q');
  window.addEventListener('DOMContentLoaded', () => {
    if (handlers.question) {
      handlers.question({ payload: { id: -2, reason: 'Looks like an Anthropic API key', source: 'WindowsTerminal.exe',
        preview: 'sk-ant-api03-••••••••••••••••••Kf9w', minutes: 5, seconds: 12 } });
    }
  });
})();
