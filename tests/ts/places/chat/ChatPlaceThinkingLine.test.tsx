/**
 * What the model is thinking, in one line, on the chat page: the reply's
 * fold says it on its header after the seconds while the fold is closed and
 * the model thinks, the newest line only; the open fold shows the thinking
 * and no line; the line goes when the answer starts.
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import '@testing-library/jest-dom';
import type { RunInfo } from '../../../../src/types/generated/RunInfo';
import { NO_DRAWING, agentRun, chatTransport, conversation, wrapper, type ChatFixture } from './chatPlaceHarness';

const transport = vi.hoisted(() => ({ current: {} as unknown }));
vi.mock('../../../../src/services/transport', async () => {
  const actual = await vi.importActual<Record<string, unknown>>('../../../../src/services/transport');
  return { ...actual, getTransport: () => transport.current };
});

import ChatPlace from '../../../../src/places/chat/ChatPlace';

type Item =
  | { type: 'frame'; seq: number; data: string }
  | { type: 'thinking'; line: string }
  | { type: 'end'; info: RunInfo };

const FIRST = 'Let me check the cache key first.';
const SECOND = 'The cache key ignores the quantity.';

let fixture: ChatFixture;
/** Hands an item to the reader of the run going, and ends that run. */
let feed: (item: Item) => void;
let seq: number;

function pageTransport() {
  return {
    ...chatTransport(fixture),
    drawingAvailability: vi.fn(async () => NO_DRAWING),
    startAgentRun: vi.fn(async (id: string) => agentRun(id, 1, 'queued')),
    // A run read as the test feeds it, until it ends or its reader leaves.
    readRunEvents: async function* (_id: string, _after: number, signal: AbortSignal) {
      const queue: Item[] = [];
      let wake = () => {};
      feed = (item) => {
        queue.push(item);
        wake();
      };
      signal.addEventListener('abort', () => wake());
      while (!signal.aborted) {
        while (queue.length > 0) {
          const item = queue.shift()!;
          yield item;
          if (item.type === 'end') return;
        }
        await new Promise<void>((resolve) => (wake = resolve));
      }
    },
  };
}

const stub = () => transport.current as ReturnType<typeof pageTransport>;

function emit(event: object) {
  feed({ type: 'frame', seq: ++seq, data: JSON.stringify(event) });
}

/** The reply's fold header. */
const fold = () => screen.getByRole('button', { name: /^(Thinking|Thought)/ });

beforeEach(() => {
  window.localStorage.clear();
  fixture = { conversations: [conversation(1, 'The shop bug')], rows: {}, runs: [], frames: {} };
  seq = 0;
  feed = () => {};
  transport.current = pageTransport();
});

describe('ChatPlace, the thinking line', () => {
  /** A message sent, whose reply has started thinking. */
  async function thinking() {
    const user = userEvent.setup();
    render(<ChatPlace modelName="Qwen3.8-27B" modelId={7} serverPort={4321} conversationId={1} />, { wrapper });
    await waitFor(() => expect(screen.queryByText('Loading messages…')).not.toBeInTheDocument());
    await user.type(screen.getByRole('textbox', { name: 'Message' }), 'find the bug{Enter}');
    await waitFor(() => expect(stub().startAgentRun).toHaveBeenCalledTimes(1));
    emit({ type: 'reasoning_delta', content: `${FIRST} It only uses the SKU.` });
    await waitFor(() => expect(fold()).toHaveTextContent(/^Thinking…/));
    return user;
  }

  it('says the newest line after the seconds once the fold is closed, and none while it is open', async () => {
    const user = await thinking();
    feed({ type: 'thinking', line: FIRST });
    expect(fold()).toHaveAttribute('aria-expanded', 'true');
    expect(fold()).not.toHaveTextContent(FIRST);

    await user.click(fold());
    await waitFor(() => expect(fold()).toHaveTextContent(new RegExp(`^Thinking….* · ${FIRST}$`)));
    feed({ type: 'thinking', line: SECOND });
    await waitFor(() => expect(fold()).toHaveTextContent(new RegExp(` · ${SECOND}$`)));
    expect(fold()).not.toHaveTextContent(FIRST);

    await user.click(fold());
    expect(fold()).toHaveAttribute('aria-expanded', 'true');
    expect(fold()).not.toHaveTextContent(SECOND);
  });

  it('drops the line when the answer starts', async () => {
    const user = await thinking();
    await user.click(fold());
    feed({ type: 'thinking', line: FIRST });
    await waitFor(() => expect(fold()).toHaveTextContent(FIRST));

    emit({ type: 'text_delta', content: 'The cache key leaves out the quantity.' });
    await screen.findByText('The cache key leaves out the quantity.');
    expect(fold()).not.toHaveTextContent(FIRST);
  });
});
