/**
 * A run's thinking line, as the runtime holds it.
 *
 * It comes beside the run's log (`event: thinking`) and is held beside the
 * messages (`thinkingLine`), the newest only; no message ever holds it. It
 * goes when the frame that starts answer text or a tool call is drawn, and
 * none outlives the run or the reading of it.
 */

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { waitFor } from '@testing-library/react';

vi.mock('../../../../src/services/platform', () => ({
  appLogger: { debug: vi.fn(), warn: vi.fn(), error: vi.fn(), info: vi.fn() },
}));

import { FakeDaemon } from '../../fixtures/fakeDaemon';
import { conversation, mount, send } from './runtimeHarness';
import { resetRemoteState } from '../../../../src/services/remoteRegistry';

const local = { conversationId: 1, conversation: conversation(1) };
const FIRST = 'Let me check the cache key first.';
const SECOND = 'The cache key ignores the quantity.';

describe('useGglibRuntime, the thinking line', () => {
  let daemon: FakeDaemon;

  beforeEach(() => {
    daemon = new FakeDaemon();
    vi.stubGlobal('fetch', vi.fn(daemon.fetch));
    resetRemoteState();
  });
  afterEach(() => vi.unstubAllGlobals());

  /** A send whose run is thinking, read by the page. */
  async function thinking() {
    const hook = await mount(local);
    send(hook, 'find the bug');
    await waitFor(() => expect(daemon.only().streams).toHaveLength(1));
    const id = daemon.only().info.id;
    daemon.emit(id, { type: 'reasoning_delta', content: `${FIRST} It only` });
    await waitFor(() => expect(JSON.stringify(hook.result.current.messages)).toContain('It only'));
    return { hook, id };
  }

  it('holds the newest line beside the messages, and no message ever holds one', async () => {
    const { hook, id } = await thinking();
    expect(hook.result.current.thinkingLine).toBeNull();

    daemon.thinking(id, FIRST);
    await waitFor(() => expect(hook.result.current.thinkingLine).toBe(FIRST));
    daemon.thinking(id, SECOND);
    await waitFor(() => expect(hook.result.current.thinkingLine).toBe(SECOND));

    expect(JSON.stringify(hook.result.current.messages)).not.toContain(SECOND);
    expect(daemon.only().info.last_seq).toBe(1);
  });

  it.each([
    ['answer text', { type: 'text_delta', content: 'The key' }],
    ['a tool call being written', { type: 'tool_call_writing', tool_name: 'read_file', display_name: 'Read File', tokens: 1 }],
    [
      'a tool call started',
      { type: 'tool_call_start', tool_call: { id: 'c1', name: 'read_file', arguments: {} }, display_name: 'Read File' },
    ],
  ])('drops the line on the frame that starts %s', async (_, frame) => {
    const { hook, id } = await thinking();
    daemon.thinking(id, FIRST);
    await waitFor(() => expect(hook.result.current.thinkingLine).toBe(FIRST));

    daemon.emit(id, frame);

    await waitFor(() => expect(hook.result.current.thinkingLine).toBeNull());
  });

  it('keeps the line through more thinking and through empty answer text', async () => {
    const { hook, id } = await thinking();
    daemon.thinking(id, FIRST);
    daemon.emit(id, { type: 'text_delta', content: '' });
    daemon.emit(id, { type: 'reasoning_delta', content: ' uses the SKU.' });
    await waitFor(() => expect(JSON.stringify(hook.result.current.messages)).toContain('uses the SKU.'));

    expect(hook.result.current.thinkingLine).toBe(FIRST);
  });

  it('holds no line once the run ends', async () => {
    const { hook, id } = await thinking();
    daemon.thinking(id, FIRST);
    await waitFor(() => expect(hook.result.current.thinkingLine).toBe(FIRST));

    void daemon.finish(id, 'failed');

    await waitFor(() => expect(hook.result.current.isRunning).toBe(false));
    expect(hook.result.current.thinkingLine).toBeNull();
  });

  it('holds no line of a run that is no longer read', async () => {
    const { hook, id } = await thinking();
    daemon.thinking(id, FIRST);
    await waitFor(() => expect(hook.result.current.thinkingLine).toBe(FIRST));

    hook.rerender({});

    await waitFor(() => expect(hook.result.current.thinkingLine).toBeNull());
  });

  it('a line that is not one is not shown', async () => {
    const { hook, id } = await thinking();
    daemon.sendThinkingData(id, '{"text":"no line key"}');
    daemon.sendThinkingData(id, 'not json');
    daemon.emit(id, { type: 'reasoning_delta', content: ' more.' });

    await waitFor(() => expect(JSON.stringify(hook.result.current.messages)).toContain('more.'));
    expect(hook.result.current.thinkingLine).toBeNull();
  });
});
