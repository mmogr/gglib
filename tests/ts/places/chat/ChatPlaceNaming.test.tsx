/**
 * A chat's name on the chat page. The daemon names a chat before its first
 * reply's run ends, so the page reads the chat list again at that end: until
 * then the chat reads `New Chat`, and from then on its title, in its head
 * and in the list alike.
 */

import { it, expect, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import type { RunInfo } from '../../../../src/types/generated/RunInfo';
import { agentRun, chatTransport, ChatPlaceWithList, conversation, wrapper, type ChatFixture } from './chatPlaceHarness';

const transport = vi.hoisted(() => ({ current: {} as unknown }));
vi.mock('../../../../src/services/transport', async () => {
  const actual = await vi.importActual<Record<string, unknown>>('../../../../src/services/transport');
  return { ...actual, getTransport: () => transport.current };
});

it('reads New Chat until its first reply ends, then the title the daemon gave it', async () => {
  const fixture: ChatFixture = {
    conversations: [conversation(1, '')],
    rows: { 1: [{ id: 11, conversation_id: 1, role: 'user', content: 'What is two plus two?', created_at: '2026-10-08T09:00:00Z' }] },
    runs: [agentRun('r1', 1, 'in_progress')],
    frames: {},
  };
  let end: (info: RunInfo) => void = () => {};
  const ended = new Promise<RunInfo>((resolve) => { end = resolve; });
  transport.current = {
    ...chatTransport(fixture),
    readRunEvents: async function* () {
      yield { type: 'end' as const, info: await ended };
    },
  };
  render(<ChatPlaceWithList modelName="qwen3" modelId={7} conversationId={1} />, { wrapper });
  // The head is drawn again with the turns: read once the reply is being written.
  await screen.findByText('What is two plus two?');
  await screen.findByRole('button', { name: 'Stop' });
  expect(screen.getByRole('heading', { name: 'New Chat' })).toBeInTheDocument();

  fixture.conversations = [conversation(1, 'Adding two and two')];
  fixture.runs = [agentRun('r1', 1, 'completed')];
  end(fixture.runs[0]);

  await waitFor(() => {
    expect(screen.getByRole('heading', { name: 'Adding two and two' })).toBeInTheDocument();
    expect(screen.getByRole('option', { name: 'Adding two and two' })).toBeInTheDocument();
  });
});
