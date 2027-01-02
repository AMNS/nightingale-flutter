// Scores in cloud storage of the user's own: Dropbox and Google Drive. The page talks to them itself, so there is no
// server of ours in between, and no scores of anybody's are with us. See lib/cloud_web.dart.
globalThis.nightingaleCloud = (() => {
  // These say which app it is. They aren't secret: every page that uses such a service has them in it. A
  // service without them isn't offered.
  const keys = globalThis.nightingaleCloudKeys ?? {
    dropbox: 'kbeb8jue34ri890',
    google: {
      client: '315570536830-o6pcckv2ll3edn0liqdja0gmvsl9tg2e.apps.googleusercontent.com',
      // Google only takes it from our own sites, and only for choosing files.
      key: 'AIzaSyDW-6lKLKFVpdp9Ix96P76IEZrAzZRmRdI',
      project: '315570536830',
    },
  };

  const openable = /\.(ngl|nl|musicxml|mxl|xml|midi?|gp|gpx|gp[345])$/i;
  const again = (title) => new Error(`${title} wants you to sign in again.`);

  /** What a service said was wrong */
  async function refused(title, answer) {
    let why = '';
    try {
      const text = await answer.text();
      try {
        const said = JSON.parse(text);
        why = said.error_summary ?? said.error?.message ?? said.error_description ?? text;
      } catch {
        why = text;
      }
    } catch { /* Then only the number */ }
    return new Error(`${title} says: ${why.slice(0, 200) || answer.status}`);
  }

  function kept(name) {
    try { return JSON.parse(localStorage.getItem(`nightingale-${name}`)); } catch { return null; }
  }
  function keep(name, what) {
    try {
      if (what === null) localStorage.removeItem(`nightingale-${name}`);
      else localStorage.setItem(`nightingale-${name}`, JSON.stringify(what));
    } catch { /* Then it is only until the page goes. */ }
  }

  const url64 = (bytes) => btoa(String.fromCharCode(...bytes))
    .replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
  const random = () => url64(crypto.getRandomValues(new Uint8Array(48)));

  function dropbox() {
    const title = 'Dropbox';
    // { refresh }, which lasts until the user takes it back, and what it gave, which lasts for hours
    let account = kept('dropbox');
    let token = null;
    let until = 0;
    let waiting = null;

    async function ask(body) {
      const answer = await fetch('https://api.dropboxapi.com/oauth2/token', {
        method: 'POST',
        body: new URLSearchParams({ client_id: keys.dropbox, ...body }),
      });
      if (answer.status === 400 && body.refresh_token) {
        account = null;
        keep('dropbox', null);
        throw again(title);
      }
      if (!answer.ok) throw await refused(title, answer);
      const got = await answer.json();
      token = got.access_token;
      until = Date.now() + (got.expires_in - 300) * 1000;
      return got;
    }

    async function call(address, { arg, body, type }) {
      for (let times = 0; ; times++) {
        if (!account) throw again(title);
        if (!token || Date.now() > until) {
          await ask({ grant_type: 'refresh_token', refresh_token: account.refresh });
        }
        const headers = { Authorization: `Bearer ${token}` };
        if (type) headers['Content-Type'] = type;
        // Headers can only have ASCII.
        if (arg) {
          headers['Dropbox-API-Arg'] = JSON.stringify(arg).replace(/[\u007f-\uffff]/g,
            (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, '0')}`);
        }
        const answer = await fetch(address, { method: 'POST', headers, body });
        if (answer.status === 401 && times === 0) {
          token = null;
          continue;
        }
        if (!answer.ok) throw await refused(title, answer);
        return answer;
      }
    }
    const json = async (what, body) => (await call(`https://api.dropboxapi.com/2/${what}`,
      { body: JSON.stringify(body), type: 'application/json' })).json();
    const file = (f) => ({
      id: f.id,
      name: f.path_display.slice(1),
      when: Date.parse(f.client_modified),
      place: f.path_display,
      version: f.rev,
    });

    return {
      title,
      isSignedIn: () => account !== null,
      async signIn() {
        waiting?.();
        // Right away: a browser only lets a click open a window.
        const page = open('about:blank', '_blank', 'popup,width=640,height=760');
        if (!page) throw new Error('The browser didn’t let Dropbox’s sign-in open. Allow pop-ups for this page.');
        const [verifier, state] = [random(), random()];
        const hash = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(verifier));
        const back = new URL('signed-in.html', document.baseURI).href;
        // That page tells this one what came of it. They can't always reach each other otherwise.
        const channel = new BroadcastChannel('nightingale-signed-in');
        const came = new Promise((done, failed) => {
          waiting = () => failed(new Error(''));
          channel.onmessage = ({ data }) => {
            const said = new URLSearchParams(data);
            if (said.get('state') === state) done(said);
          };
        });
        page.location = 'https://www.dropbox.com/oauth2/authorize?' + new URLSearchParams({
          client_id: keys.dropbox,
          response_type: 'code',
          redirect_uri: back,
          state,
          token_access_type: 'offline',
          code_challenge_method: 'S256',
          code_challenge: url64(new Uint8Array(hash)),
        });
        try {
          const said = await came;
          // The user didn't want to.
          if (!said.get('code')) return false;
          const got = await ask({
            grant_type: 'authorization_code',
            code: said.get('code'),
            code_verifier: verifier,
            redirect_uri: back,
          });
          account = { refresh: got.refresh_token };
          keep('dropbox', account);
          return true;
        } catch (e) {
          if (e.message === '') return false;
          throw e;
        } finally {
          waiting = null;
          channel.close();
        }
      },
      /** The user doesn't want to after all. */
      cancel() { waiting?.(); },
      async signOut() {
        try {
          await call('https://api.dropboxapi.com/2/auth/token/revoke', {});
        } catch { /* It is forgotten here in any case. */ }
        account = token = null;
        keep('dropbox', null);
      },
      async list() {
        let got = await json('files/list_folder', { path: '', recursive: true });
        const all = [...got.entries];
        while (got.has_more) {
          got = await json('files/list_folder/continue', { cursor: got.cursor });
          all.push(...got.entries);
        }
        return all.filter((f) => f['.tag'] === 'file').map(file);
      },
      async read(known) {
        const answer = await call('https://content.dropboxapi.com/2/files/download', { arg: { path: known.id } });
        const about = answer.headers.get('dropbox-api-result');
        const now = about ? file(JSON.parse(about)) : known;
        return { now, data: new Uint8Array(await answer.arrayBuffer()) };
      },
      /** Write it. If somebody else has since, or there is one with its name, it gets another name. */
      async write(known, data) {
        const mode = known.version ? { '.tag': 'update', update: known.version } : 'add';
        const place = known.place ?? `/${known.name}`;
        const answer = await call('https://content.dropboxapi.com/2/files/upload', {
          arg: { path: place, mode, autorename: true },
          body: data,
          type: 'application/octet-stream',
        });
        const now = await answer.json();
        return { now: file(now), isOther: now.path_lower !== place.toLowerCase() };
      },
    };
  }

  function google() {
    const title = 'Google Drive';
    // Only for files that Nightingale made, or that the user chose
    const scope = 'https://www.googleapis.com/auth/drive.file';
    const fields = 'id,name,modifiedTime,headRevisionId';
    let token = null;
    let until = 0;
    let waiting = null;
    const loaded = {};
    function load(address) {
      loaded[address] ??= new Promise((done, failed) => {
        const script = document.createElement('script');
        script.src = address;
        script.onload = done;
        script.onerror = () => {
          delete loaded[address];
          failed(new Error('Google can’t be reached.'));
        };
        document.head.append(script);
      });
      return loaded[address];
    }

    // Google gives pages without a server access for an hour, and then wants a window again, which closes by itself.
    async function signIn() {
      waiting?.();
      await load('https://accounts.google.com/gsi/client');
      const got = await new Promise((done, failed) => {
        waiting = () => done(null);
        globalThis.google.accounts.oauth2.initTokenClient({
          client_id: keys.google.client,
          scope,
          prompt: '',
          callback: done,
          error_callback: (e) => (e.type === 'popup_closed' ? done(null)
            : failed(new Error('The browser didn’t let Google’s sign-in open. Allow pop-ups for this page.'))),
        }).requestAccessToken();
      });
      waiting = null;
      if (!got || got.error === 'access_denied') return false;
      if (got.error) throw new Error(`Google says: ${got.error_description ?? got.error}`);
      if (!globalThis.google.accounts.oauth2.hasGrantedAllScopes(got, scope)) {
        throw new Error('Nightingale can’t do anything in Google Drive unless you allow it there.');
      }
      token = got.access_token;
      until = Date.now() + (got.expires_in - 60) * 1000;
      return true;
    }

    async function call(address, how = {}) {
      if (!token || Date.now() > until) {
        if (!await signIn()) throw again(title);
      }
      const headers = { Authorization: `Bearer ${token}`, ...how.headers };
      const answer = await fetch(`https://www.googleapis.com/${address}`, { ...how, headers });
      if (answer.status === 401) {
        token = null;
        throw again(title);
      }
      if (!answer.ok) throw await refused(title, answer);
      return answer;
    }
    const file = (f) => ({
      id: f.id,
      name: f.name,
      when: Date.parse(f.modifiedTime),
      version: f.headRevisionId ?? f.modifiedTime,
    });
    const about = async (id) =>
      file(await (await call(`drive/v3/files/${encodeURIComponent(id)}?fields=${fields}`)).json());

    return {
      title,
      // So that the window can open right after a click
      prepare: () => load('https://accounts.google.com/gsi/client').catch(() => {}),
      isSignedIn: () => token !== null && Date.now() < until,
      signIn,
      cancel() { waiting?.(); },
      async signOut() {
        if (token) globalThis.google.accounts.oauth2.revoke(token, () => {});
        token = null;
      },
      async list() {
        const all = [];
        let next = '';
        do {
          const asked = new URLSearchParams({
            q: 'trashed = false',
            orderBy: 'modifiedTime desc',
            pageSize: '1000',
            fields: `nextPageToken,files(${fields})`,
            ...(next && { pageToken: next }),
          });
          const got = await (await call(`drive/v3/files?${asked}`)).json();
          all.push(...got.files);
          next = got.nextPageToken;
        } while (next);
        return all.map(file);
      },
      /** Files that Nightingale didn't make have to be chosen in Google's own window first. */
      async pick() {
        if (!token || Date.now() > until) {
          if (!await signIn()) return null;
        }
        await load('https://apis.google.com/js/api.js');
        await new Promise((done) => gapi.load('picker', done));
        const picker = globalThis.google.picker;
        const id = await new Promise((done) => {
          new picker.PickerBuilder()
            .addView(new picker.DocsView().setIncludeFolders(true))
            .setOAuthToken(token)
            .setDeveloperKey(keys.google.key)
            .setAppId(keys.google.project)
            .setCallback((said) => {
              if (said.action === picker.Action.PICKED) done(said.docs[0].id);
              if (said.action === picker.Action.CANCEL) done(null);
            })
            .build()
            .setVisible(true);
        });
        return id && about(id);
      },
      async read(known) {
        const now = await about(known.id);
        const answer = await call(`drive/v3/files/${encodeURIComponent(known.id)}?alt=media`);
        return { now, data: new Uint8Array(await answer.arrayBuffer()) };
      },
      async write(known, data) {
        const type = 'application/octet-stream';
        let name = known.name;
        let isOther = false;
        if (known.id) {
          // Nothing tells it to refuse if it has changed, so ask first.
          if ((await about(known.id)).version === known.version) {
            const answer = await call(
              `upload/drive/v3/files/${encodeURIComponent(known.id)}?uploadType=media&fields=${fields}`,
              { method: 'PATCH', headers: { 'Content-Type': type }, body: data });
            return { now: file(await answer.json()), isOther };
          }
          isOther = true;
          name = name.replace(/(\.[^.]*)?$/, ' (conflicted copy)$1');
        }
        const edge = `nightingale-${random()}`;
        const body = new Blob([
          `--${edge}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n${JSON.stringify({ name })}`,
          `\r\n--${edge}\r\nContent-Type: ${type}\r\n\r\n`, data, `\r\n--${edge}--`,
        ]);
        const answer = await call(`upload/drive/v3/files?uploadType=multipart&fields=${fields}`, {
          method: 'POST',
          headers: { 'Content-Type': `multipart/related; boundary=${edge}` },
          body,
        });
        return { now: file(await answer.json()), isOther };
      },
    };
  }

  const services = {};
  if (keys.dropbox) services.dropbox = dropbox();
  if (keys.google.client) services.google = google();

  // Files that were opened or are to be written, by the path that the app knows them by
  const files = new Map();
  let count = 0;
  function know(service, file) {
    const path = `/cloud/${++count}/${file.name.split('/').pop()}`;
    files.set(path, { service, file });
    return path;
  }

  return {
    names: () => Object.keys(services),
    title: (name) => services[name].title,
    prepare(name) { services[name].prepare?.(); },
    isSignedIn: (name) => services[name].isSignedIn(),
    /** Whether the user did */
    signIn: (name) => services[name].signIn(),
    cancel(name) { services[name].cancel(); },
    signOut: (name) => services[name].signOut(),
    /** Files that can be opened: { id, name, when, ... }, the last first */
    async list(name) {
      const all = await services[name].list();
      return all.filter((f) => openable.test(f.name)).sort((a, b) => b.when - a.when);
    },
    canPick: (name) => 'pick' in services[name],
    pick: (name) => services[name].pick(),
    /** { path, data } */
    async open(name, file) {
      const { now, data } = await services[name].read(file);
      return { path: know(name, now), data };
    },
    /** A path for a new file, or for one to replace */
    place: (name, file) => know(name, typeof file === 'string' ? { name: file } : file),
    has: (path) => files.has(path),
    /** Returns the name that it got, if that isn't its own because somebody else changed it, or null. */
    async write(path, data) {
      const known = files.get(path);
      const { now, isOther } = await services[known.service].write(known.file, data);
      known.file = now;
      return isOther ? now.name : null;
    },
  };
})();
