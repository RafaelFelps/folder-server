(() => {
  const $ = id => document.getElementById(id);

  // Filter, ignoring case and accents.
  const plain = s => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
  const filter = $('filter');
  if (filter) {
    const rows = [...$('entries').children].map(el => [el, plain(el.dataset.entry)]);
    const apply = () => {
      const text = plain(filter.value.trim());
      let shown = 0;
      for (const [el, name] of rows) {
        el.hidden = !name.includes(text);
        if (!el.hidden) shown++;
      }
      $('no-match').hidden = shown > 0;
    };
    filter.addEventListener('input', apply);
    apply();
  }

  // Uploads: button, drag and drop, one file at a time with progress.
  const area = $('upload');
  if (!area) return;
  const input = $('upload-input');
  const waiting = [];
  let busy = false, failed = false;

  function add(files) {
    waiting.push(...files);
    if (!busy) next();
  }

  function next() {
    const file = waiting.shift();
    if (!file) {
      busy = false;
      if (!failed) setTimeout(() => { if (!busy) location.reload(); }, 700);
      return;
    }
    busy = true;
    const row = $('upload-item').content.firstElementChild.cloneNode(true);
    const status = row.querySelector('[data-name=status]');
    const bar = row.querySelector('[role=progressbar]');
    const progress = p => {
      bar.setAttribute('aria-valuenow', p);
      bar.firstElementChild.style.transform = `translateX(-${100 - p}%)`;
    };
    const finish = (state, text) => {
      row.dataset.state = state;
      status.textContent = text;
      if (state === 'error') failed = true;
      next();
    };
    row.querySelector('[data-name=file]').textContent = file.name;
    $('upload-items').appendChild(row);
    $('upload-queue').hidden = false;

    const x = new XMLHttpRequest();
    x.open('POST', location.pathname + '?upload=' + encodeURIComponent(file.name));
    x.upload.onprogress = e => {
      if (!e.lengthComputable || !e.total) return;
      const p = Math.floor(e.loaded / e.total * 100);
      progress(p);
      status.textContent = p + '%';
    };
    x.onload = () => {
      if (x.status !== 201) return finish('error', 'Failed: ' + (x.responseText || 'error ' + x.status));
      progress(100);
      finish('done', x.responseText === file.name ? 'Done' : 'Saved as ' + x.responseText);
    };
    x.onerror = () => finish('error', 'Failed: connection lost');
    x.send(file);
  }

  $('upload-button').addEventListener('click', () => input.click());
  input.addEventListener('change', () => { add(input.files); input.value = ''; });
  for (const type of ['dragenter', 'dragover']) {
    document.addEventListener(type, e => { e.preventDefault(); area.dataset.over = ''; });
  }
  document.addEventListener('dragleave', e => { if (!e.relatedTarget) delete area.dataset.over; });
  document.addEventListener('drop', e => {
    e.preventDefault();
    delete area.dataset.over;
    if (e.dataTransfer && e.dataTransfer.files.length) add(e.dataTransfer.files);
  });
  window.addEventListener('beforeunload', e => { if (busy) { e.preventDefault(); e.returnValue = ''; } });
})();
