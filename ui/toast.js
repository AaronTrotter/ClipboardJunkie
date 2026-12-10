// The question shown when a copy looks sensitive.
// One question at a time; a newer copy replaces the one showing (the older one gets the default answer when its time runs out).
let current = null;
function answer(choice) {
  if (current == null) return;
  invoke('sensitive_answer', { id: current, choice });
  current = null;
}
['temporary', 'keep', 'never'].forEach((c) => ($(c).onclick = () => answer(c)));
listen('question', (e) => {
  const q = e.payload;
  current = q.id;
  $('why').textContent = q.source ? `${q.reason}, from ${q.source.replace(/\.exe$/i, '')}` : q.reason;
  $('secret').textContent = q.preview;
  $('mins').textContent = q.minutes;
  const bar = $('bar');
  bar.style.transition = 'none';
  bar.style.width = '100%';
  requestAnimationFrame(() => requestAnimationFrame(() => {
    bar.style.transition = `width ${q.seconds}s linear`;
    bar.style.width = '0%';
  }));
});
