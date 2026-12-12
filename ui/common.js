// Shared by every ClipboardJunkie page.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);

const isMac = /Mac/.test(navigator.platform || navigator.userAgent);

/** Ctrl on Windows, Cmd on macOS. */
const primary = (e) => (isMac ? e.metaKey : e.ctrlKey);

// On macOS, any element with data-mac shows that text (with its <kbd> tags) in place of the Windows wording.
if (isMac) {
  document.querySelectorAll('[data-mac]').forEach((e) => (e.innerHTML = e.dataset.mac));
}

function el(tag, cls, text) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
}

/** "just now", "5 min ago", "3 h ago", "2 days ago", then the date. */
function ago(ms) {
  const s = Math.max(0, (Date.now() - ms) / 1000);
  if (s < 45) return 'just now';
  if (s < 3600) return `${Math.round(s / 60)} min ago`;
  if (s < 86400) return `${Math.round(s / 3600)} h ago`;
  if (s < 86400 * 7) {
    const d = Math.round(s / 86400);
    return d === 1 ? 'yesterday' : `${d} days ago`;
  }
  return new Date(ms).toLocaleDateString();
}

function bytes(n) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return `${(n / 1024).toFixed(0)} KB`;
  if (n < 1024 ** 3) return `${(n / 1024 ** 2).toFixed(1)} MB`;
  return `${(n / 1024 ** 3).toFixed(2)} GB`;
}
