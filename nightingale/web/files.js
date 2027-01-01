// Files in a browser. Chrome and Edge can write to those that were opened. Every browser has a place of its
// own, where scores can be kept, and changes that weren't saved. Nothing of it leaves the device.
// See lib/browser_files_web.dart.
globalThis.nightingaleFiles = (() => {
  // Files on the disk, by the path that the app knows them by
  const handles = new Map();
  let opened = 0;

  const kinds = [{
    description: 'Scores',
    accept: { 'application/octet-stream': ['.ngl', '.nl', '.musicxml', '.mxl', '.xml', '.mid', '.midi',
      '.gp', '.gpx', '.gp3', '.gp4', '.gp5', '.recording'] },
  }];

  /** What a picker gives, or null if it was cancelled */
  async function pick(ask) {
    try {
      return await ask();
    } catch (e) {
      if (e.name === 'AbortError') return null;
      throw e;
    }
  }

  function know(handle) {
    const path = `/disk/${++opened}/${handle.name}`;
    handles.set(path, handle);
    return path;
  }

  // The browser's own place: `scores` by name, and `drafts` of this page and others
  let place = null;
  function open() {
    place ??= new Promise((done, failed) => {
      const asked = indexedDB.open('nightingale', 1);
      asked.onupgradeneeded = () => {
        asked.result.createObjectStore('scores');
        asked.result.createObjectStore('drafts');
      };
      asked.onsuccess = () => done(asked.result);
      asked.onerror = () => {
        place = null;
        failed(asked.error);
      };
    });
    return place;
  }

  async function inStore(name, mode, act) {
    const store = (await open()).transaction(name, mode).objectStore(name);
    return new Promise((done, failed) => {
      const asked = act(store);
      // A write is there only once all of it is.
      store.transaction.oncomplete = () => done(asked.result);
      store.transaction.onerror = () => failed(store.transaction.error);
      store.transaction.onabort = () => failed(store.transaction.error ?? new Error('There is no room.'));
    });
  }

  async function all(name) {
    const [keys, values] = await Promise.all([
      inStore(name, 'readonly', (s) => s.getAllKeys()),
      inStore(name, 'readonly', (s) => s.getAll()),
    ]);
    return keys.map((key, i) => ({ key, ...values[i] })).sort((a, b) => b.when - a.when);
  }

  // Each page that is open holds a lock with its name, so that others leave its drafts alone.
  const page = crypto.randomUUID?.() ?? `${Date.now()}-${Math.random()}`;
  const lock = (name) => `nightingale-page-${name}`;
  navigator.locks?.request(lock(page), () => new Promise(() => {}));

  return {
    /** Whether files on the disk can be written to */
    canWrite: () => 'showOpenFilePicker' in globalThis,

    /** Ask for a file. { path, data }, or null */
    async open() {
      const picked = await pick(() => showOpenFilePicker({ types: kinds, excludeAcceptAllOption: false }));
      if (!picked) return null;
      const file = await picked[0].getFile();
      return { path: know(picked[0]), data: new Uint8Array(await file.arrayBuffer()) };
    },

    /** Ask where to save, and give a path for that, or null */
    async place(name) {
      const picked = await pick(() => showSaveFilePicker({ suggestedName: name }));
      return picked && know(picked);
    },

    isOnDisk: (path) => handles.has(path),

    async write(path, data) {
      const handle = handles.get(path);
      const how = { mode: 'readwrite' };
      if (await handle.queryPermission?.(how) !== 'granted' &&
          await handle.requestPermission?.(how) !== 'granted') {
        throw new Error('The browser wasn’t allowed to write to it.');
      }
      const to = await handle.createWritable();
      await to.write(data);
      await to.close();
    },

    /** Keep a score in the browser, under its name. */
    async keep(name, data) {
      await inStore('scores', 'readwrite', (s) => s.put({ data, when: Date.now() }, name));
      // Ask that it isn't deleted when room is short. Not every browser agrees.
      navigator.storage?.persist?.().catch(() => {});
    },
    async forget(name) {
      await inStore('scores', 'readwrite', (s) => s.delete(name));
    },
    /** { key, when, data } for each score, the last first */
    kept: () => all('scores'),

    /** Keep changes to a score of this page that haven't been saved. */
    async keepDraft(id, title, data) {
      await inStore('drafts', 'readwrite', (s) => s.put({ page, title, data, when: Date.now() }, `${page}/${id}`));
    },
    async dropDraft(id) {
      await inStore('drafts', 'readwrite', (s) => s.delete(`${page}/${id}`));
    },
    /** Drafts of pages that are gone */
    async lostDrafts() {
      const held = (await navigator.locks?.query())?.held ?? [];
      const open = new Set(held.map((l) => l.name));
      return (await all('drafts')).filter((d) => d.page !== page && !open.has(lock(d.page)));
    },
    async dropLostDrafts() {
      for (const { key } of await this.lostDrafts()) {
        await inStore('drafts', 'readwrite', (s) => s.delete(key));
      }
    },
  };
})();
