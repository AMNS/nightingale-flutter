// Reports by email, for people without a GitHub account: all mail is forwarded, and what the
// app's Help menu began also becomes an issue, without who sent it. See README.md.

import PostalMime from 'postal-mime';

// These are the same in nightingale/lib/report.dart, which a test there checks.
const SUBJECT = /^Nightingale (problem|request):/i;
const NOTICE = 'What you write below will be public on GitHub, without your name or address.';

const LABEL = 'from email';
/** The text comes before attached files, and only it is needed: this is enough of the message. */
const MOST_READ = 256 * 1024;
const MOST_TEXT = 20000;

export default {
  async email(message, env) {
    // It can be read only once, so before it goes on.
    let raw = null;
    try {
      raw = await new Response(message.raw).arrayBuffer();
    } catch (e) {
      console.error(`Can't be read: ${e.message}`);
    }
    // Then this, so that nothing is lost whatever happens after it. If this fails, the sender's
    // server tries again.
    await message.forward(env.FORWARD_TO);
    try {
      if (raw) console.log(await report(message, raw, env));
    } catch (e) {
      // Not again: that would forward it twice.
      console.error(`No issue: ${e.message}`);
    }
  },
};

/** Make an issue of a message if it should be one, and say what was done. */
export async function report(message, raw, env, ask = fetch) {
  const subject = message.headers.get('subject') ?? '';
  if (!SUBJECT.test(subject)) return 'Only forwarded: not from the menu';
  const automatic = message.headers.get('auto-submitted') ?? 'no';
  if (automatic.toLowerCase() !== 'no') return 'Only forwarded: an automatic reply';

  const mail = await PostalMime.parse(raw.slice(0, MOST_READ));
  const issue = issueFrom(subject, mail, raw.byteLength > MOST_READ);
  if (!issue) return 'Only forwarded: nothing was written';

  const most = Number(env.MOST_A_DAY);
  if ((await today(env, ask)) >= most) return `Only forwarded: ${most} came today already`;
  const made = await github(env, ask, 'issues', issue);
  return `Issue ${made.number}`;
}

/** What the issue says, or null if the form was sent as it was. */
export function issueFrom(subject, mail, cut = false) {
  const isProblem = SUBJECT.exec(subject)[1].toLowerCase() === 'problem';
  // The words of the subject are not encoded once it is parsed.
  const title = clean((mail.subject ?? subject).replace(SUBJECT, ''))
    .replace(/\s+/g, ' ')
    .trim();
  const text = written(mail);
  const answers = text.split('\n').filter((l) => !/^(#|Version:|System:)/.test(l));
  if (!title && !answers.join('').trim()) return null;

  const usual = isProblem ? 'A problem, by email' : 'A request, by email';
  const files = mail.attachments?.length || cut;
  const body = [
    '_This came by email. Whoever sent it can’t see comments here._',
    markdown(text.slice(0, MOST_TEXT)),
    files ? '_There may be files with it, which are only in the email._' : '',
  ];
  return {
    title: plain(title.slice(0, 120)) || usual,
    body: body.filter(Boolean).join('\n\n'),
    labels: [LABEL, isProblem ? 'bug' : 'enhancement'],
  };
}

/** What someone wrote, without the notice, what they answered to, and their signature */
function written(mail) {
  let text = mail.text ?? '';
  if (!text.trim() && mail.html) {
    text = mail.html
      .replace(/<(style|script|head)\b[\s\S]*?<\/\1>/gi, '')
      .replace(/<br\b[^>]*>|<\/(p|div|li|h\d)>/gi, '\n')
      .replace(/<[^>]*>/g, '')
      .replace(/&#x([0-9a-f]+);|&#(\d+);|&(nbsp|lt|gt|quot|amp);/gi, decodeEntity);
  }
  text = text.replace(/\r\n?/g, '\n');
  // A line with only two dashes begins a signature. Those of phones have no such line.
  text = text.split(/^-- ?$/m)[0];
  text = text.replace(/^(Sent from my|Get Outlook for) .*$/gim, '');
  // Mail programs break long lines.
  const notice = new RegExp(NOTICE.replace(/[.]/g, '\\.').replace(/ /g, '\\s+'));
  return clean(text.replace(notice, '')).trim();
}

const NAMED_ENTITIES = {
  nbsp: ' ',
  lt: '<',
  gt: '>',
  quot: '"',
  amp: '&',
};

function decodeEntity(match, hex, dec, name) {
  if (hex !== undefined || dec !== undefined) {
    const code = hex !== undefined ? Number.parseInt(hex, 16) : Number.parseInt(dec, 10);
    if (code === 0 || code > 0x10ffff || (code >= 0xd800 && code <= 0xdfff)) return '';
    return String.fromCodePoint(code);
  }
  return NAMED_ENTITIES[name.toLowerCase()] ?? match;
}

/** Without addresses, which people write in their signatures */
const clean = (text) => text.replace(/[^\s<>()"',;:]+@[^\s<>()"',;:]+\.[a-z]{2,}/gi, '[address]');

/** Nobody is notified by what others write. */
const plain = (text) => text.replace(/@/g, '@\u200b');

/** As it was written: no pictures, links, HTML or notifications. Our headings stay. */
function markdown(text) {
  const line = (l) => {
    const heading = /^# (.*)$/.exec(l);
    const safe = plain(heading ? heading[1] : l)
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/[\\`*_[\]#|~!>]/g, '\\$&')
      .replace(/:\/\//g, ':\u200b//')
      .replace(/^\s+/, '');
    if (heading) return `\n### ${safe}\n`;
    return safe ? `${safe}  ` : '';
  };
  return text.split('\n').map(line).join('\n').replace(/\n{3,}/g, '\n\n').trim();
}

/** How many issues there are of the last 24 hours that came like this */
async function today(env, ask) {
  const since = new Date(Date.now() - 24 * 60 * 60 * 1000).toISOString();
  const most = Number(env.MOST_A_DAY);
  const perPage = 100;
  let count = 0;
  // Sorted newest-created first so we can stop as soon as we pass `since`.
  for (let page = 1; page <= 5; page++) {
    const query = new URLSearchParams({
      labels: LABEL,
      state: 'all',
      sort: 'created',
      direction: 'desc',
      since,
      per_page: String(perPage),
      page: String(page),
    });
    const batch = await github(env, ask, `issues?${query}`);
    const recent = batch.filter((i) => i.created_at >= since).length;
    count += recent;
    if (count >= most || recent < batch.length || batch.length < perPage) break;
  }
  return count;
}

async function github(env, ask, what, body) {
  const answer = await ask(`https://api.github.com/repos/${env.REPO}/${what}`, {
    method: body ? 'POST' : 'GET',
    headers: {
      Accept: 'application/vnd.github+json',
      Authorization: `Bearer ${env.GITHUB_TOKEN}`,
      'User-Agent': 'nightingale-report-mail',
      'X-GitHub-Api-Version': '2022-11-28',
    },
    body: body && JSON.stringify(body),
  });
  if (!answer.ok) throw new Error(`GitHub said ${answer.status}`);
  return answer.json();
}
