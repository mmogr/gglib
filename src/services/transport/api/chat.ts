/**
 * Chat API module.
 * Handles conversations and messages for the chat feature.
 */

import { apiFetch, get, post, put, del } from './client';
import type { ConversationId, MessageId } from '../types/ids';
import type {
  ConversationSummary,
  CreateConversationParams,
  SavedThread,
} from '../types/chat';
import type { AttachmentInfo } from '../../../types/generated/AttachmentInfo';
import type { ChatChange } from '../../../types/generated/ChatChange';
import type { ChatChanged } from '../../../types/generated/ChatChanged';
import type { ConversationSettingsPatch } from '../../../types/generated/ConversationSettingsPatch';
import type { CreateConversationRequest } from '../../../types/generated/CreateConversationRequest';
import type { KeepPicture } from '../../../types/generated/KeepPicture';
import type { UpdateConversationRequest } from '../../../types/generated/UpdateConversationRequest';

/**
 * List all conversations.
 */
export async function listConversations(): Promise<ConversationSummary[]> {
  return get<ConversationSummary[]>('/api/conversations');
}

/**
 * Create a new conversation.
 * Returns the new conversation ID, which the route sends as a bare number.
 */
export async function createConversation(
  params: CreateConversationParams
): Promise<ConversationId> {
  const body: CreateConversationRequest = {
    title: params.title ?? null,
    model_id: params.modelId ?? null,
    system_prompt: params.systemPrompt ?? null,
    model: params.model ?? null,
  };
  return post<ConversationId>('/api/conversations', body);
}

/**
 * Update a conversation's title.
 */
export async function updateConversationTitle(
  id: ConversationId,
  title: string
): Promise<void> {
  const body: UpdateConversationRequest = { title };
  await put<void>(`/api/conversations/${id}`, body);
}

/**
 * Update a conversation's system prompt.
 */
export async function updateConversationSystemPrompt(
  id: ConversationId,
  systemPrompt: string | null
): Promise<void> {
  // No `title` key: the daemon leaves a field it is not sent as it is.
  const body: Partial<UpdateConversationRequest> = { system_prompt: systemPrompt };
  await put<void>(`/api/conversations/${id}`, body);
}

/**
 * Change a conversation's model, tools or tool limits: only the settings in
 * `settings` change, each to what it says, and a `null` model or limit is
 * cleared; the daemon refuses a limit outside a run's bounds, and a model on
 * another machine than the one a chat with saved messages ran on.
 */
export async function updateConversationSettings(
  id: ConversationId,
  settings: ConversationSettingsPatch
): Promise<void> {
  // A null title, and no `system_prompt` key: the daemon leaves both as they are.
  const body: UpdateConversationRequest = { title: null, settings };
  await put<void>(`/api/conversations/${id}`, body);
}

/**
 * Delete a conversation.
 */
export async function deleteConversation(id: ConversationId): Promise<void> {
  await del<void>(`/api/conversations/${id}`);
}

/**
 * A conversation as the page reads it: every saved message, the branch
 * points its family holds along them, and whether it ends in a question
 * nothing answers (ADR 0017).
 */
export async function getThread(conversationId: ConversationId): Promise<SavedThread> {
  return get<SavedThread>(`/api/conversations/${conversationId}/thread`);
}

/**
 * A conversation's export file, as its text: every saved message, each
 * image's bytes beside its info as a `data:` URL, or its info alone when
 * the store could not give them. The text is the file `gglib chat export`
 * writes, so the page saves it as it comes; its shape is `ChatExport`.
 */
export async function exportConversation(conversationId: ConversationId): Promise<string> {
  const response = await apiFetch(`/api/conversations/${conversationId}/export`);
  return response.text();
}

/**
 * Edit, regenerate or branch a conversation. A change that would rewrite a
 * saved reply is made on a new branch of it, which the answer names; the
 * answer also says whether that chat is now to be answered.
 */
export async function changeConversation(
  conversationId: ConversationId,
  change: ChatChange,
): Promise<ChatChanged> {
  return post<ChatChanged>(`/api/conversations/${conversationId}/changes`, change);
}

/**
 * Keep a picture beside the one it was made from: `kept.image`, already in
 * this machine's store, joins the tool row that carries `kept.from`, after
 * the images that row has. The answer is the row's images, the newest last.
 */
export async function keepPicture(
  conversationId: ConversationId,
  kept: KeepPicture,
): Promise<AttachmentInfo[]> {
  return post<AttachmentInfo[]>(`/api/conversations/${conversationId}/pictures`, kept);
}

/**
 * Delete a message and all subsequent messages.
 * Returns how many were deleted, which the route sends as a bare number.
 */
export async function deleteMessage(id: MessageId): Promise<number> {
  return del<number>(`/api/messages/${id}`);
}
