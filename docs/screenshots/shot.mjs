// Usage: node shot.mjs <url> <out.png> [steps.json] [--rename from=to]...
//
// Opens the web dashboard in headless Chrome and screenshots it after the
// steps have run. W and H set the viewport (1440×900 by default), at 2× so
// the picture is crisp at README width (SCALE says otherwise); SCHEME=light
// asks for the light theme; DUMP=<file> also writes the page's visible text,
// which is the quickest way to learn what a step should click.
//
// --rename replaces text on the page just before the shot, as render.mjs
// does for a terminal, for a path that should not name this machine's user.
// No picture is kept when the page's text, after the renames, still holds a
// detail of this machine: its account, its names, its addresses. private.mjs
// has the list.
import puppeteer from 'puppeteer-core';
import fs from 'node:fs';
import { findPrivate } from './private.mjs';

const args = process.argv.slice(2);
const renames = args.flatMap((a, i) => {
  if (a !== '--rename') return [];
  const pair = args[i + 1];
  if (!(pair?.indexOf('=') > 0)) throw new Error(`--rename wants from=to, not ${pair}`);
  return [[pair.slice(0, pair.indexOf('=')), pair.slice(pair.indexOf('=') + 1)]];
});
const [url, out, stepsFile] = args.filter((a, i) => a !== '--rename' && args[i - 1] !== '--rename');
if (!url || !out) {
  console.error('usage: node shot.mjs <url> <out.png> [steps.json] [--rename from=to]...');
  process.exit(2);
}
const steps = stepsFile ? JSON.parse(fs.readFileSync(stepsFile, 'utf8')) : [];

const browser = await puppeteer.launch({
  executablePath: process.env.CHROME || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  headless: true,
  args: ['--hide-scrollbars', '--force-color-profile=srgb'],
});
const page = await browser.newPage();
await page.setViewport({ width: +(process.env.W || 1440), height: +(process.env.H || 900), deviceScaleFactor: +(process.env.SCALE || 2) });
await page.emulateMediaFeatures([{ name: 'prefers-color-scheme', value: process.env.SCHEME || 'dark' }]);
page.on('pageerror', (e) => console.error('pageerror', e.message));
// A closed shadow root cannot be reached from the page's own script, so
// every root is opened: the picture is the same, and its text can be
// renamed and read.
await page.evaluateOnNewDocument(() => {
  const attach = Element.prototype.attachShadow;
  Element.prototype.attachShadow = function attachShadow(init) {
    return attach.call(this, { ...init, mode: 'open' });
  };
});

await page.goto(url, { waitUntil: 'load', timeout: 30000 });
// The dashboard holds an event stream open, so Chrome's network-idle never
// comes; wait for the page to have rendered something instead. The tray
// panel holds little text, so its steps file waits for what it shows.
await page.waitForFunction(() => document.body.innerText.trim().length > 0, { timeout: 30000 });
await new Promise((r) => setTimeout(r, 1500));

for (const s of steps) {
  if (s.click) {
    const el = await page.waitForSelector(s.click, { timeout: 10000 });
    await el.click();
  }
  if (s.clickText) {
    // The deepest element whose whole text is this, so a row's label wins
    // over the row and the row over the list.
    const handle = await page.waitForFunction((t) => {
      const all = [...document.querySelectorAll('button, a, [role=tab], [role=button], [role=menuitem], li, span, div, p, h1, h2, h3')];
      const hits = all.filter((e) => e.textContent.trim() === t);
      return hits.length ? hits[hits.length - 1] : null;
    }, { timeout: 10000 }, s.clickText);
    await handle.asElement().click();
  }
  if (s.type) await page.keyboard.type(s.type, { delay: 10 });
  if (s.press) await page.keyboard.press(s.press);
  if (s.waitText) await page.waitForFunction((t) => document.body.innerText.includes(t), { timeout: s.timeout || 60000 }, s.waitText);
  if (s.sleep) await new Promise((r) => setTimeout(r, s.sleep));
}
await new Promise((r) => setTimeout(r, 600));

// Every text node, every field's value and every picture's stand-in text,
// in each shadow root and each frame that can be read too, so what is drawn
// is renamed wherever the page put it. An element is known by its tag: one
// from a frame is not an instance of this page's classes.
//
// A page can lay one path out as several text nodes, with a place to break
// the line between its folders, so a root's text is searched as one string
// and a match is rewritten across the nodes it spans: the new text goes
// where the match began, and the rest of the match is taken out.
const rename = () =>
  page.evaluate((pairs) => {
    const swap = (t) => pairs.reduce((text, [from, to]) => text.replaceAll(from, to), t);
    const visit = (root) => {
      const nodes = [];
      const walker = (root.ownerDocument ?? root).createTreeWalker(root.body ?? root, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) nodes.push(node);
      for (const [from, to] of pairs) {
        let joined = '';
        const starts = nodes.map((node) => {
          const start = joined.length;
          joined += node.nodeValue;
          return start;
        });
        const hits = [];
        for (let i = joined.indexOf(from); i >= 0; i = joined.indexOf(from, i + from.length)) hits.push(i);
        // Last first, so the places of the earlier ones still hold.
        for (const hit of hits.reverse()) {
          const end = hit + from.length;
          const first = starts.findLastIndex((start) => start <= hit);
          const last = starts.findLastIndex((start) => start < end);
          const head = nodes[first].nodeValue.slice(0, hit - starts[first]);
          const tail = nodes[last].nodeValue.slice(end - starts[last]);
          if (first === last) {
            nodes[first].nodeValue = head + to + tail;
            continue;
          }
          nodes[first].nodeValue = head + to;
          for (let k = first + 1; k < last; k++) nodes[k].nodeValue = '';
          nodes[last].nodeValue = tail;
        }
      }
      for (const el of root.querySelectorAll('*')) {
        if (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA') {
          const text = swap(el.value);
          if (text !== el.value) el.value = text;
        }
        if (el.hasAttribute('alt')) el.setAttribute('alt', swap(el.getAttribute('alt')));
        if (el.shadowRoot) visit(el.shadowRoot);
        if (['IFRAME', 'FRAME', 'OBJECT', 'EMBED'].includes(el.tagName)) {
          try {
            if (el.contentDocument) visit(el.contentDocument);
          } catch {
            // A frame that cannot be read is refused by the check below.
          }
        }
      }
    };
    visit(document);
  }, renames);
// What the picture shows, read two ways. The first is Chrome's own account
// of the text it laid out, in every document and shadow root: what a style
// puts before or after an element and a broken picture's stand-in text are
// in it, as drawn. The second walks the page: its text, what its fields
// hold, their placeholders and stand-in texts, in each shadow root and each
// frame. A frame whose document cannot be read is said so, and no picture
// of it is kept.
const cdp = await page.createCDPSession();
const laidOut = async () => {
  const { documents, strings } = await cdp.send('DOMSnapshot.captureSnapshot', { computedStyles: [] });
  return documents.flatMap((d) => d.layout.text.filter((i) => i >= 0).map((i) => strings[i])).join('\n');
};
const walked = () =>
  page.evaluate(() => {
    const parts = [document.title];
    const visit = (root) => {
      parts.push(root.body ? root.body.innerText : root.textContent);
      for (const el of root.querySelectorAll('*')) {
        if (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA') parts.push(el.value, el.placeholder);
        if (el.hasAttribute('alt')) parts.push(el.getAttribute('alt'));
        for (const pseudo of ['::before', '::after']) {
          const content = getComputedStyle(el, pseudo).content;
          if (content && content !== 'none' && content !== 'normal') parts.push(content);
        }
        if (el.shadowRoot) visit(el.shadowRoot);
        if (['IFRAME', 'FRAME', 'OBJECT', 'EMBED'].includes(el.tagName)) {
          let inner = null;
          try {
            inner = el.contentDocument;
          } catch {
            inner = null;
          }
          if (inner) visit(inner);
          else parts.push('\u0000unreadable frame');
        }
      }
    };
    visit(document);
    return parts.join('\n');
  });
const shown = async () => `${await walked()}\n${await laidOut()}`;

// The page can draw again between the rename and the shot, so the text is
// read on both sides of it: a picture is kept only when both are clean.
await rename();
const before = await shown();
const png = await page.screenshot({ type: 'png' });
const after = await shown();
await browser.close();
const kinds = [...new Set([...findPrivate(before), ...findPrivate(after)])];
if (`${before}${after}`.includes('\u0000unreadable frame')) kinds.push('a frame whose text cannot be read, so nothing can be said');
if (kinds.length) {
  console.error(`refused: ${url.split('#')[0]} shows ${kinds.join(' and ')} of this machine; ${out} was not written.`);
  console.error('Add a --rename for it, or take the picture from a copy that does not print it.');
  process.exit(3);
}
fs.writeFileSync(out, png);
if (process.env.DUMP) fs.writeFileSync(process.env.DUMP, after);
console.log('wrote', out);
