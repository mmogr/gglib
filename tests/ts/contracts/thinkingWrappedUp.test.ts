/**
 * A reply whose thinking a person wrapped up says so on a reopened chat as
 * it did live, in the words the CLI prints.
 *
 * The daemon saves the mark on the row under the key `gglib-core`'s replay
 * names (`THINKING_WRAPPED_UP_KEY`), and the CLI prints Rust's
 * `THINKING_WRAPPED_UP`; the page loads the one and shows the other.
 */

import { describe, it, expect, vi } from 'vitest';
import type { GglibMessage, GglibMessageCustom } from '../../../src/types/messages';
import { rust } from './rustSource';

vi.mock('../../../src/services/platform', () => ({
  appLogger: { debug: vi.fn(), info: vi.fn(), warn: vi.fn(), error: vi.fn() },
}));

import { buildLoadedMessage } from '../../../src/hooks/useChatPersistence/buildLoadedMessage';
import { THINKING_WRAPPED_UP, foldSummary } from '../../../src/readings/turnFigures';

const constant = (path: string, name: string): string => {
  const found = new RegExp(`pub const ${name}: &str = "([^"]*)";`).exec(rust(path));
  if (!found) throw new Error(`${name} is not in ${path}`);
  return found[1];
};

const loaded = (metadata: Record<string, unknown>) =>
  buildLoadedMessage(
    { id: 12, conversation_id: 1, role: 'assistant', content: 'It restarts.', created_at: '2026-11-29T09:13:00Z', metadata },
    1,
  ) as GglibMessage;

const custom = (m: GglibMessage) => (m.metadata as { custom?: GglibMessageCustom }).custom;

describe('a wrapped-up reply, reopened', () => {
  it('is read from the key the daemon saves it under, and a reply not wrapped up says nothing', () => {
    const key = constant('crates/gglib-core/src/domain/agent/replay.rs', 'THINKING_WRAPPED_UP_KEY');
    expect(custom(loaded({ thinking: 'Hmm.', [key]: true }))?.thinkingWrappedUp).toBe(true);
    expect(custom(loaded({ thinking: 'Hmm.' }))?.thinkingWrappedUp).toBeUndefined();
  });

  it('says it in the words the CLI prints', () => {
    expect(THINKING_WRAPPED_UP).toBe(constant('crates/gglib-core/src/domain/runs/wire.rs', 'THINKING_WRAPPED_UP'));
    expect(foldSummary({ thinking: true, live: false, seconds: 2, toolCalls: 0, wrappedUp: true })).toBe(
      `Thought for 2 s · ${THINKING_WRAPPED_UP}`,
    );
  });
});
