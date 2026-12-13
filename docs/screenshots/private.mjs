// What a picture must not show: the details of the machine that takes it.
//
// `forbidden()` reads them from this machine: the account's name and home
// folder, its full name, the computer's names, the addresses of its network
// interfaces and git's email. `findPrivate(text)` names the kinds of them
// `text` holds, whatever its case and whatever white space breaks it up, and
// `assertClean(text, where)` exits with status 3 on any, saying which kind
// and where, without printing the value. shot.mjs and render.mjs search what
// they are about to draw, after their renames, so a recording made without
// the right --rename is refused rather than committed.
//
// A remote invite is searched too. Its ticket (`pipe…`, also what its QR
// code holds) spells the addresses the machine can be reached at: those of
// its interfaces and, once it has reached a relay, the public address the
// relay saw. A ticket is refused when it holds a public address or one of
// this machine's, so an invite is only ever pictured from a machine whose
// addresses are throwaway, such as a container on a network of its own. A QR
// code is not read, so `qrWithoutTicket` refuses a terminal screen that draws
// one with no ticket beside it to read in its place.
//
// FORBID adds more, separated by commas: a device's name, a second account.
// A value shorter than three characters is not looked for, since it would be
// found in ordinary words.
import { execFileSync } from 'node:child_process';
import os from 'node:os';

const ask = (cmd, args) => {
  try {
    return execFileSync(cmd, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
  } catch {
    return '';
  }
};

let list;
export function forbidden() {
  if (list) return list;
  const user = os.userInfo();
  const found = [
    ['the account name', user.username],
    ['the home folder', user.homedir],
    ['the full name', ask('id', ['-F'])],
    ['the host name', os.hostname()],
    ['the host name', os.hostname().split('.')[0]],
    ['the computer name', ask('scutil', ['--get', 'ComputerName'])],
    ['the computer name', ask('scutil', ['--get', 'LocalHostName'])],
    ["git's email", ask('git', ['config', '--get', 'user.email'])],
    ["git's email", ask('git', ['config', '--global', '--get', 'user.email'])],
  ];
  for (const addresses of Object.values(os.networkInterfaces())) {
    for (const a of addresses ?? []) {
      if (a.internal) continue;
      found.push(['a network address', a.address.split('%')[0]]);
      if (a.mac && a.mac !== '00:00:00:00:00:00') found.push(['a network address', a.mac]);
    }
  }
  for (const extra of (process.env.FORBID || '').split(',')) found.push(['a FORBID value', extra.trim()]);
  const seen = new Set();
  list = found
    .map(([kind, value]) => [kind, value.toLowerCase()])
    .filter(([, value]) => value.length >= 3 && !seen.has(value) && seen.add(value));
  return list;
}

// Colours and cursor moves sit between the letters of what a terminal
// printed; they are taken out before the search, as record.py does.
// A character-set choice (`ESC ( B`) is among them: `tput sgr0` sends one.
export const ANSI = /\x1b(\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(\x07|\x1b\\)|[()*+].|[@-Z\\-_])/g;

const BASE32 = 'abcdefghijklmnopqrstuvwxyz234567';
const unbase32 = (text) => {
  const bytes = [];
  let bits = 0;
  let held = 0;
  for (const c of text) {
    held = (held << 5) | BASE32.indexOf(c);
    bits += 5;
    if (bits >= 8) {
      bits -= 8;
      bytes.push((held >> bits) & 0xff);
    }
  }
  return bytes;
};

const v4 = (b) => b.join('.');
const v6 = (b) => {
  const groups = [];
  for (let i = 0; i < 16; i += 2) groups.push(((b[i] << 8) | b[i + 1]).toString(16));
  return groups.join(':');
};
const publicV4 = ([a, b]) =>
  !(a === 10 || a === 127 || (a === 172 && b >= 16 && b < 32) || (a === 192 && b === 168) || (a === 169 && b === 254));
// Private (fc00::/7), link-local (fe80::/10) and loopback are not public.
const publicV6 = (b) => !((b[0] & 0xfe) === 0xfc || (b[0] === 0xfe && (b[1] & 0xc0) === 0x80) || v6(b) === '0:0:0:0:0:0:0:1');

/**
 * What the invite tickets in `plain` give away. A ticket's addresses are
 * each a tag, a two-byte length and a body: 1 is IPv4 and a port, 2 is IPv6
 * and a port. The bytes are searched for those records rather than read in
 * order, so a ticket of a later version is still looked into.
 */
function ticketLeaks(plain) {
  const mine = new Set();
  for (const addresses of Object.values(os.networkInterfaces())) {
    for (const a of addresses ?? []) {
      if (a.internal) continue;
      if (a.family === 'IPv4') mine.add(a.address);
      else mine.add(v6(unfold(a.address.split('%')[0])));
    }
  }
  const kinds = [];
  for (const [, body] of plain.matchAll(/pipe([a-z2-7]{40,})/g)) {
    const bytes = unbase32(body);
    for (let i = 0; i + 3 <= bytes.length; i++) {
      const [tag, hi, lo] = bytes.slice(i, i + 3);
      let address;
      let isPublic;
      if (tag === 1 && hi === 0 && lo === 6 && i + 9 <= bytes.length) {
        const octets = bytes.slice(i + 3, i + 7);
        [address, isPublic] = [v4(octets), publicV4(octets)];
      } else if (tag === 2 && hi === 0 && lo === 18 && i + 21 <= bytes.length) {
        const octets = bytes.slice(i + 3, i + 19);
        [address, isPublic] = [v6(octets), publicV6(octets)];
      } else continue;
      if (isPublic) kinds.push('an invite that holds a public address');
      else if (mine.has(address)) kinds.push('an invite that holds a network address');
    }
  }
  return kinds;
}

// An IPv6 address as its eight groups, without `::`.
function unfold(address) {
  const [head, tail = ''] = address.split('::');
  const left = head ? head.split(':') : [];
  const right = tail ? tail.split(':') : [];
  const groups = address.includes('::') ? [...left, ...Array(8 - left.length - right.length).fill('0'), ...right] : left;
  return groups.flatMap((g) => {
    const n = parseInt(g, 16);
    return [n >> 8, n & 0xff];
  });
}

/**
 * The kinds of forbidden detail `text` holds; empty when it is clean. The
 * text is searched twice, as it is and with its white space taken out, since
 * a page can lay one name out as two elements and a terminal can break a
 * ticket across two lines.
 */
export function findPrivate(text) {
  const plain = text.replace(ANSI, '').toLowerCase();
  const kinds = [];
  for (const searched of [plain, plain.replace(/\s+/g, '')]) {
    const spaceless = searched !== plain;
    for (const [kind, value] of forbidden()) {
      if (searched.includes(spaceless ? value.replace(/\s+/g, '') : value)) kinds.push(kind);
    }
    kinds.push(...ticketLeaks(searched));
  }
  return [...new Set(kinds)];
}

/**
 * Whether a terminal's screen draws a QR code with no ticket in its text: ten
 * rows running, each of sixteen blocks or more with half blocks among them,
 * which is how gglib draws one, and no `pipe…` string. A dashboard's bars
 * are full blocks alone. The code holds the same pairing string, and nothing
 * here can read it, so such a screen is refused rather than trusted.
 */
export function qrWithoutTicket(screen) {
  let run = 0;
  let longest = 0;
  for (const row of screen.split('\n')) {
    const drawn = (row.match(/[▀▄█]/g) ?? []).length >= 16 && (row.match(/[▀▄]/g) ?? []).length >= 2;
    run = drawn ? run + 1 : 0;
    longest = Math.max(longest, run);
  }
  return longest >= 10 && !/pipe[a-z2-7]{40,}/i.test(screen.replace(/\s+/g, ''));
}

export function assertClean(text, where) {
  const kinds = findPrivate(text);
  if (!kinds.length) return;
  console.error(`refused: ${where} shows ${kinds.join(' and ')} of this machine.`);
  console.error('Add a --rename for it, or take the picture from a copy that does not print it.');
  process.exit(3);
}
