import assert from 'node:assert/strict';
import { test } from 'node:test';
import worker, { report as reportRaw } from './worker.js';

const report = async (m, env, ask) =>
  reportRaw(m, await new Response(m.raw).arrayBuffer(), env, ask);

const env = {
  FORWARD_TO: 'owner@example.com',
  GITHUB_TOKEN: 'secret',
  REPO: 'a/b',
  MOST_A_DAY: '2',
};
const NOTICE = 'What you write below will be public on GitHub, without your name or address.';

function message(subject, body, { headers = {}, type = 'text/plain; charset=utf-8' } = {}) {
  const all = { From: 'Ann <ann@example.org>', Subject: subject, 'Content-Type': type, ...headers };
  const head = Object.entries(all).map(([k, v]) => `${k}: ${v}\r\n`).join('');
  const bytes = new TextEncoder().encode(`${head}\r\n${body}`);
  const forwarded = [];
  return {
    headers: new Headers(all),
    raw: new Blob([bytes]).stream(),
    forwarded,
    forward: async (to) => forwarded.push(to),
  };
}

/** GitHub, with issues of these ages in hours */
function github(...ages) {
  const made = [];
  const ask = async (url, { method, body, headers }) => {
    assert.ok(url.startsWith('https://api.github.com/repos/a/b/issues'));
    assert.equal(headers.Authorization, 'Bearer secret');
    if (method === 'GET') {
      const at = (hours) => new Date(Date.now() - hours * 3600000).toISOString();
      return Response.json(ages.map((a) => ({ created_at: at(a) })));
    }
    made.push(JSON.parse(body));
    return Response.json({ number: 7 }, { status: 201 });
  };
  return { ask, made };
}

const form = `${NOTICE}\r\n\r\n# What happened?\r\n\r\n\r\n# How can we make it happen?\r\n\r\n\r\nVersion: 0.2\r\nSystem: macos\r\n`;

test('a report becomes an issue, without who sent it', async () => {
  const body = form
    .replace('happened?\r\n', 'happened?\r\nIt *crashed*, @someone <img src=x> ![p](https://x.y/z)\r\n')
    .concat('\r\n-- \r\nAnn Example\r\n555 1234');
  const { ask, made } = github(30);
  const said = await report(message('Nightingale problem: Beams ann@example.org', body), env, ask);
  assert.equal(said, 'Issue 7');
  const [issue] = made;
  assert.equal(issue.title, 'Beams [address]');
  assert.deepEqual(issue.labels, ['from email', 'bug']);
  assert.match(issue.body, /### What happened\?\n\nIt \\\*crashed\\\*, @\u200bsomeone &lt;img src=x\\>/);
  assert.match(issue.body, /Version: 0\.2/);
  for (const no of ['Ann', 'ann@', '555', '![', 'https://', '<img', 'public on GitHub']) {
    assert.ok(!issue.body.includes(no), no);
  }
});

test('other mail is only forwarded', async () => {
  const none = () => assert.fail('GitHub was asked');
  const is = async (m, why) => assert.match(await report(m, env, none), why);
  await is(message('Buy now', 'Cheap'), /not from the menu/);
  await is(message('Re: Nightingale problem: x', 'Thanks'), /not from the menu/);
  await is(message('Nightingale problem: ', form), /nothing was written/);
  const away = { headers: { 'Auto-Submitted': 'auto-replied' } };
  await is(message('Nightingale problem: x', 'Away', away), /automatic/);
});

test('there is a limit for a day', async () => {
  const m = () => message('Nightingale request: Lutes', 'Letters');
  const full = github(1, 2, 40);
  assert.match(await report(m(), env, full.ask), /2 came today/);
  assert.equal(full.made.length, 0);
  const free = github(1, 40);
  await report(m(), env, free.ask);
  assert.deepEqual(free.made[0].labels, ['from email', 'enhancement']);
});

test('HTML, encoded subjects, broken lines and attached files', async () => {
  const wrapped = NOTICE.replace('GitHub, without', 'GitHub,\r\nwithout');
  const file = 'A'.repeat(76) + '\r\n';
  const body = [
    '--B', 'Content-Type: text/plain; charset=utf-8', '', wrapped, '', 'Größe', '',
    '--B', 'Content-Type: application/zip', 'Content-Transfer-Encoding: base64',
    'Content-Disposition: attachment; filename="a.zip"', '', file.repeat(8000), '--B--', '',
  ].join('\r\n');
  const mixed = message('Nightingale problem: =?UTF-8?Q?Gr=C3=B6=C3=9Fe?=', body, {
    type: 'multipart/mixed; boundary=B',
  });
  const { ask, made } = github();
  await report(mixed, env, ask);
  assert.equal(made[0].title, 'Größe');
  assert.match(made[0].body, /Größe/);
  assert.match(made[0].body, /files with it/);
  assert.ok(!/AAAA|public on|name or/.test(made[0].body));

  const html = message('Nightingale request: ', '<p>One</p><div>Two &amp; three</div>', {
    type: 'text/html',
  });
  await report(html, env, ask);
  assert.equal(made[1].title, 'A request, by email');
  assert.match(made[1].body, /One {2}\nTwo &amp; three/);
});

test('it is forwarded even if GitHub fails, and only once', async (t) => {
  t.mock.method(globalThis, 'fetch', async () => new Response('', { status: 401 }));
  const error = t.mock.method(console, 'error', () => {});
  const m = message('Nightingale problem: x', 'y');
  await worker.email(m, env);
  assert.deepEqual(m.forwarded, ['owner@example.com']);
  assert.match(error.mock.calls[0].arguments[0], /GitHub said 401/);
});

test('daily limit requests created-desc and stops past since', async () => {
  const at = (hours) => new Date(Date.now() - hours * 3600000).toISOString();
  let gets = 0;
  const ask = async (url, { method }) => {
    if (method === 'GET') {
      gets++;
      const params = new URL(url).searchParams;
      assert.equal(params.get('sort'), 'created');
      assert.equal(params.get('direction'), 'desc');
      if (params.get('page') === '1') {
        const recent = Array.from({ length: 100 }, () => ({ created_at: at(1) }));
        return Response.json(recent);
      }
      assert.fail('Should have stopped on page 1 once daily limit was reached');
    }
    assert.fail('Should have hit daily limit');
  };
  const said = await report(message('Nightingale request: More', 'Details'), env, ask);
  assert.match(said, /2 came today/);
  assert.equal(gets, 1);

  let olderGets = 0;
  const askOlder = async (url, { method }) => {
    if (method === 'GET') {
      olderGets++;
      const batch = Array.from({ length: 99 }, () => ({ created_at: at(1) }));
      batch.push({ created_at: at(48) });
      return Response.json(batch);
    }
    return Response.json({ number: 7 }, { status: 201 });
  };
  const envHigh = { ...env, MOST_A_DAY: '200' };
  const saidOlder = await report(message('Nightingale request: More', 'Details'), envHigh, askOlder);
  assert.match(saidOlder, /Issue 7/);
  assert.equal(olderGets, 1);
});

test('HTML entities decode in a single pass and drop NUL and surrogates', async () => {
  const { ask, made } = github();
  const html = message(
    'Nightingale problem: Entity',
    '<p>&#x3C;img&#62; &#x26;lt; &#xD800;&#0;hi</p>',
    { type: 'text/html' },
  );
  await report(html, env, ask);
  assert.match(made[0].body, /&lt;img\\> &amp;lt; hi/);
  assert.ok(!made[0].body.includes('<img'));
  assert.ok(!made[0].body.includes('\u0000'));
});
