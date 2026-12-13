/**
 * The size picker in a real engine: moving the selection and closing the
 * picker raise nothing, and a size is drawn on one line inside its column.
 *
 * PickASize scrolls the selected row into view from an effect. React takes
 * an effect's return value as its cleanup, and calls it when the effect runs
 * again or the component unmounts. Chromium (156 here) and Edge (157, the
 * WebView2 of the desktop app on Windows) return a Promise from
 * scrollIntoView, so an effect that returns that call's value hands React a
 * cleanup that is not a function. WebKit returns undefined, and jsdom has no
 * scrollIntoView at all.
 *
 * jsdom has no layout either. The Size column is one width for the header
 * and every row, so a size is drawn whole only in a column as wide as the
 * widest size there is (https://github.com/mmogr/gglib/issues/2400).
 */

import { afterEach, beforeAll, beforeEach, describe, expect, it, vi, type MockInstance } from 'vitest';
import { page } from 'vitest/browser';
import { cleanup, render } from '@testing-library/react';
import '../../../src/styles/tailwind.css';
import { PickASize } from '../../../src/inspector/hf/PickASize';
import type { HfQuantization } from '../../../src/types';

const MIB = 1024 * 1024;

const quant = (label: string, sizeMib: number): HfQuantization => ({
  label,
  role: 'Weights',
  file_path: `X-${label}.gguf`,
  size_bytes: sizeMib * MIB,
  size_mb: sizeMib,
  is_sharded: false,
  shard_count: null,
  projector: null,
  fit: null,
  fit_word: null,
  picked: false,
});

const QUANTS = [quant('Q4_K_M', 2400), quant('Q6_K', 3100), quant('Q8_0', 4000)];

const picker = (selected: HfQuantization) => (
  <PickASize quantizations={QUANTS} selected={selected} onSelect={() => {}} onDownload={() => {}} queueFull={false} />
);

describe('PickASize in a browser engine', () => {
  let consoleError: MockInstance<typeof console.error>;
  const uncaught: unknown[] = [];
  const onError = (event: ErrorEvent) => uncaught.push(event.error ?? event.message);

  beforeEach(() => {
    uncaught.length = 0;
    consoleError = vi.spyOn(console, 'error');
    window.addEventListener('error', onError);
  });

  afterEach(() => {
    window.removeEventListener('error', onError);
    vi.restoreAllMocks();
  });

  /** Select the first size, move to the last, close the picker. */
  const moveAndClose = () => {
    const view = render(picker(QUANTS[0]));
    expect(view.getByRole('option', { selected: true }).textContent).toContain('Q4_K_M');
    view.rerender(picker(QUANTS[2]));
    expect(view.getByRole('option', { selected: true }).textContent).toContain('Q8_0');
    view.unmount();
    // React reports an effect that returns anything but a function or
    // undefined with console.error in development.
    expect(consoleError).not.toHaveBeenCalled();
    expect(uncaught).toEqual([]);
  };

  it("raises nothing with this engine's own scrollIntoView", () => {
    // A spy that calls through, so the engine still answers: it holds the
    // test to a picker that did scroll.
    const scroll = vi.spyOn(Element.prototype, 'scrollIntoView');
    moveAndClose();
    expect(scroll).toHaveBeenCalledTimes(2);
  });

  // The same steps with scrollIntoView answering as Chromium and Edge do, so
  // an engine that returns undefined (WebKit) holds the picker to it too.
  it('raises nothing when scrollIntoView returns a Promise', () => {
    const scroll = vi
      .spyOn(Element.prototype, 'scrollIntoView')
      .mockImplementation(() => Promise.resolve() as unknown as undefined);
    moveAndClose();
    expect(scroll).toHaveBeenCalledTimes(2);
  });
});

/** A row's size, as CSS names its font. */
const SIZE_FONT = "14px 'IBM Plex Sans Variable'";

/** The inspector at its narrowest, in px (`useInspectorWidth`). */
const NARROWEST = 320;

/** The same with a scrollbar that takes room, as a webview on Windows draws one: 17 px. */
const NARROWEST_SCROLLED = NARROWEST - 17;

const GIB = 1024 * MIB;

/**
 * Sizes of nine, ten and eleven characters as `formatSize` writes them.
 * Eleven is the most it writes below a tebibyte, and `1023.99 MiB` is the
 * widest of those as drawn.
 */
const SIZES: ReadonlyArray<readonly [label: string, bytes: number, shown: string]> = [
  ['UD-Q4_K_M', 19.81 * GIB, '19.81 GiB'],
  ['dflash-Qwen4-35B-A3B-Q4_K_M', 229.22 * MIB, '229.22 MiB'],
  ['BF16', 105.06 * GIB, '105.06 GiB'],
  ['F32', 1023.99 * GIB, '1023.99 GiB'],
  ['imatrix', 1023.99 * MIB, '1023.99 MiB'],
];

const sized = SIZES.map(([label, bytes]) => ({ ...quant(label, bytes / MIB), size_bytes: Math.round(bytes) }));

/** The picker as the inspector holds it (`HfInspector`'s padding), `width` px wide, with no size selected. */
const drawn = (width: number) =>
  render(
    <div className="p-md" style={{ width, boxSizing: 'border-box' }}>
      <PickASize quantizations={sized} selected={undefined} onSelect={() => {}} onDownload={() => {}} queueFull={false} />
    </div>,
  );

/** The cell that shows `shown`, and the box of each line its text is drawn on. */
const sizeCell = (view: ReturnType<typeof render>, shown: string) => {
  const cell = view.getByText(shown);
  const range = document.createRange();
  range.selectNodeContents(cell);
  const lines = Array.from(range.getClientRects()).filter((rect) => rect.width > 0);
  return { cell, lines };
};

describe('PickASize as an engine lays it out', () => {
  beforeAll(async () => {
    await page.viewport(1280, 800);
    // The app's own font, loaded before a width is read: a fallback's
    // figures are another width.
    await document.fonts.load(SIZE_FONT, SIZES.map(([, , shown]) => shown).join(' '));
    expect([...document.fonts].filter((face) => face.status === 'loaded').map((face) => face.family.replace(/["']/g, ''))).toContain(
      'IBM Plex Sans Variable',
    );
  });

  afterEach(cleanup);

  it('has the stylesheet: a row is a grid of three columns', () => {
    // Without the app's classes every cell here is an inline box, and the
    // rest of this block would be reading a table the app never draws.
    const view = drawn(NARROWEST);
    const { cell } = sizeCell(view, '19.81 GiB');
    const row = cell.parentElement as HTMLElement;
    expect(getComputedStyle(row).display).toBe('grid');
    expect(getComputedStyle(row).gridTemplateColumns.split(' ')).toHaveLength(3);
    expect(getComputedStyle(cell).textAlign).toBe('right');
    expect(view.container.firstElementChild?.getBoundingClientRect().width).toBe(NARROWEST);
  });

  it.each([NARROWEST_SCROLLED, NARROWEST, 500])('draws every size on one line inside its column, %i px wide', (width) => {
    const view = drawn(width);
    for (const [, , shown] of SIZES) {
      const { cell, lines } = sizeCell(view, shown);
      const box = cell.getBoundingClientRect();
      expect(lines, `"${shown}" is one line`).toHaveLength(1);
      expect(lines[0].left, `"${shown}" starts inside its column`).toBeGreaterThanOrEqual(box.left - 0.5);
      expect(lines[0].right, `"${shown}" ends inside its column`).toBeLessThanOrEqual(box.right + 0.5);
    }
  });

  it('keeps every row the same height and every size ending at one edge', () => {
    const view = drawn(NARROWEST);
    const rows = view.getAllByRole('option');
    expect(rows).toHaveLength(SIZES.length);
    const heights = rows.map((row) => row.getBoundingClientRect().height);
    for (const height of heights) expect(height).toBeCloseTo(heights[0], 1);
    const ends = SIZES.map(([, , shown]) => sizeCell(view, shown).lines[0].right);
    for (const end of ends) expect(end).toBeCloseTo(ends[0], 0);
  });
});
