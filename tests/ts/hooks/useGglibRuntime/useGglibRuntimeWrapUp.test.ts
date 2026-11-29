/**
 * Wrapping up a run's thinking, as the runtime offers it.
 *
 * The press (`wrapUp`) is offered while the run's stream says its model is
 * thinking and its info says it can be wrapped up: gone on the frame that
 * starts answer text or a tool call, back when thinking starts again, gone
 * once the run ends. What the press is answered shows or hides nothing; a
 * press that fails is an error, as a cancel that fails is. A run's mark puts
 * "wrapped up" on the message whose thinking it ended.
 */

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { act, waitFor } from '@testing-library/react';

vi.mock('../../../../src/services/platform', () => ({
  appLogger: { debug: vi.fn(), warn: vi.fn(), error: vi.fn(), info: vi.fn() },
}));

import { FakeDaemon } from '../../fixtures/fakeDaemon';
import { conversation, mount, send } from './runtimeHarness';
import { resetRemoteState } from '../../../../src/services/remoteRegistry';
import type { GglibMessageCustom } from '../../../../src/types/messages';

describe('useGglibRuntime, wrapping up the thinking', () => {
  let daemon: FakeDaemon;
  const onError = vi.fn();

  beforeEach(() => {
    daemon = new FakeDaemon();
    vi.stubGlobal('fetch', vi.fn(daemon.fetch));
    resetRemoteState();
    onError.mockReset();
  });
  afterEach(() => vi.unstubAllGlobals());

  /** A send whose run is thinking, read by the page. */
  async function thinking() {
    const hook = await mount({ conversationId: 1, conversation: conversation(1), onError });
    send(hook, 'find the bug');
    await waitFor(() => expect(daemon.only().streams).toHaveLength(1));
    const id = daemon.only().info.id;
    daemon.emit(id, { type: 'reasoning_delta', content: 'Let me look.' });
    await waitFor(() => expect(JSON.stringify(hook.result.current.messages)).toContain('Let me look.'));
    return { hook, id };
  }

  it('is offered while the model thinks, gone when its answer starts, and back when it thinks again', async () => {
    daemon.canWrapUp = true;
    const { hook, id } = await thinking();
    await waitFor(() => expect(hook.result.current.wrapUp).not.toBeNull());

    daemon.emit(id, { type: 'text_delta', content: 'The bug' });
    await waitFor(() => expect(hook.result.current.wrapUp).toBeNull());

    daemon.emit(id, { type: 'reasoning_delta', content: 'Hmm, again.' });
    await waitFor(() => expect(hook.result.current.wrapUp).not.toBeNull());

    daemon.emit(id, { type: 'tool_call_start', tool_call: { id: 'c1', name: 'read_file', arguments: {} }, display_name: 'Read File' });
    await waitFor(() => expect(hook.result.current.wrapUp).toBeNull());
  });

  it('is not offered for a run that cannot be wrapped up, one whose info leaves the field out', async () => {
    const { hook } = await thinking();
    expect(daemon.only().info.can_wrap_up).toBeUndefined();

    expect(hook.result.current.wrapUp).toBeNull();
  });

  it('asks the daemon, and the answer neither shows nor hides it', async () => {
    daemon.canWrapUp = true;
    const { hook, id } = await thinking();
    await waitFor(() => expect(hook.result.current.wrapUp).not.toBeNull());

    act(() => hook.result.current.wrapUp?.());

    await waitFor(() => expect(daemon.wrapUps).toEqual([id]));
    expect(hook.result.current.wrapUp).not.toBeNull();
    expect(onError).not.toHaveBeenCalled();
  });

  it('a press that is refused is an error, and the offer stays as the stream has it', async () => {
    daemon.canWrapUp = true;
    daemon.refuseWrapUp = { status: 404, type: 'not_found', error: 'no run has that id' };
    const { hook } = await thinking();
    await waitFor(() => expect(hook.result.current.wrapUp).not.toBeNull());

    act(() => hook.result.current.wrapUp?.());

    await waitFor(() => expect(onError).toHaveBeenCalledTimes(1));
    expect(String(onError.mock.calls[0][0])).toContain('no run has that id');
    expect(hook.result.current.wrapUp).not.toBeNull();
  });

  it("the run's mark says on its message that its thinking was wrapped up", async () => {
    daemon.canWrapUp = true;
    const { hook, id } = await thinking();

    daemon.emit(id, { type: 'thinking_wrapped_up' });

    await waitFor(() => {
      const marked = hook.result.current.messages.some(
        (m) => (m.metadata as { custom?: GglibMessageCustom } | undefined)?.custom?.thinkingWrappedUp === true,
      );
      expect(marked).toBe(true);
    });
  });

  it('is not offered once the run has ended', async () => {
    daemon.canWrapUp = true;
    const { hook, id } = await thinking();
    await waitFor(() => expect(hook.result.current.wrapUp).not.toBeNull());

    void daemon.finish(id, 'completed');

    await waitFor(() => expect(hook.result.current.isRunning).toBe(false));
    expect(hook.result.current.wrapUp).toBeNull();
  });
});
