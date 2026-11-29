/**
 * What the page asks the daemon about a conversation it shows: its saved
 * rows as thread messages, with its branch points and whether it ends in a
 * question to answer, the run live in it, and the row a message is.
 * A far chat's rows and live run are the far machine's, asked through this
 * machine's daemon; its rows head themselves with its own prompt, and each
 * reading of it is handed to whoever asked to see it (`onFarOpened`), since
 * the far list tells none of a chat's settings.
 *
 * @module savedRows
 */

import { getTransport, type ChatSource } from '../../services/transport';
import type { GglibMessage } from '../../types/messages';
import type { BranchPoint } from '../../types/generated/BranchPoint';
import type { HubChatOpen } from '../../types/generated/HubChatOpen';
import type { RunInfo } from '../../types/generated/RunInfo';
import {
  buildThreadMessages,
  type ThreadConversation,
} from '../useChatPersistence/buildThreadMessages';

/** A conversation as the thread shows it, and what the daemon says beside its messages. */
export interface SavedView {
  messages: GglibMessage[];
  /** Whether it ends in a question nothing answers: Retry answers it. */
  answerable: boolean;
  /** The branch points its family holds along it (ADR 0017). */
  points: BranchPoint[];
}

/**
 * A conversation's saved rows, as the thread shows them. A far chat is
 * handed to `onFarOpened` as the far machine answered it, every time.
 */
export async function loadSavedThread(
  conversationId: number,
  conversation: ThreadConversation | null,
  source: ChatSource = 'this',
  onFarOpened?: (open: HubChatOpen) => void,
): Promise<SavedView> {
  if (source === 'far') {
    const open = await getTransport().openFarChat(conversationId);
    onFarOpened?.(open);
    const messages = buildThreadMessages(open.messages, open.conversation, conversationId) as GglibMessage[];
    return { messages, answerable: false, points: [] };
  }
  const thread = await getTransport().getThread(conversationId);
  // Another conversation's prompt must not head this one.
  const own = conversation?.id === conversationId ? conversation : null;
  const messages = buildThreadMessages(thread.messages, own, conversationId) as GglibMessage[];
  return { messages, answerable: thread.answerable ?? false, points: thread.points ?? [] };
}

/**
 * The agent run still going in `conversationId`, if there is one, and
 * whether its thinking can be wrapped up. A far chat's live run is the one
 * the far listing names; whether it can be wrapped up is read from the far
 * machine's own info for it, in the far runs this machine may see. A run
 * that list leaves out, or a list that cannot be read, says nothing of it,
 * which reads as no: the run is still read, with nothing to wrap up.
 */
export async function liveRunFor(
  conversationId: number,
  source: ChatSource = 'this',
): Promise<Pick<RunInfo, 'id' | 'can_wrap_up'> | undefined> {
  if (source === 'far') {
    const transport = getTransport();
    const chat = (await transport.listFarChats()).find((c) => c.id === conversationId);
    if (!chat?.live_run) return undefined;
    const id = chat.live_run;
    const runs = await transport.listFarRuns().catch(() => []);
    const run = runs.find((r) => r.id === id);
    return run?.can_wrap_up === true ? { id, can_wrap_up: true } : { id };
  }
  const runs = await getTransport().listRuns();
  return runs.find(
    (run) =>
      run.kind === 'agent' &&
      run.conversation_id === conversationId &&
      (run.status === 'queued' || run.status === 'in_progress'),
  );
}

/** The saved row `message` shows, or null for one that is not saved. */
export function savedRowId(message: GglibMessage | undefined): number | null {
  const custom = (message?.metadata as { custom?: { dbId?: unknown } } | undefined)?.custom;
  if (typeof custom?.dbId === 'number') return custom.dbId;
  const match = /^db-(\d+)$/.exec(message?.id ?? '');
  return match ? Number(match[1]) : null;
}
