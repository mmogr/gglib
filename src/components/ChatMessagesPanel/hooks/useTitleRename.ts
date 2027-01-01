import { useState, useEffect, useCallback } from 'react';
import type { ConversationSummary } from '../../../services/transport';

/**
 * Options for the useTitleRename hook.
 */
export interface UseTitleRenameOptions {
  /** Currently active conversation */
  activeConversation: ConversationSummary | null;
  /** Callback to rename conversation */
  onRenameConversation: (title: string) => Promise<void>;
}

/**
 * Result returned by useTitleRename.
 */
export interface UseTitleRenameResult {
  /** Current title draft (for editing) */
  titleDraft: string;
  /** Update title draft */
  setTitleDraft: (title: string) => void;
  /** Whether rename input is visible */
  isRenaming: boolean;
  /** Start rename mode */
  startRenaming: () => void;
  /** Cancel rename mode */
  cancelRenaming: () => void;
  /** Commit the rename */
  commitRename: () => Promise<void>;
}

/**
 * The title's rename field: its draft, which follows the chat's title until
 * the field is opened, and its commit and cancel. An empty draft renames
 * nothing.
 */
export function useTitleRename({
  activeConversation,
  onRenameConversation,
}: UseTitleRenameOptions): UseTitleRenameResult {
  const [titleDraft, setTitleDraft] = useState('');
  const [isRenaming, setIsRenaming] = useState(false);

  // Sync title draft with active conversation
  useEffect(() => {
    if (activeConversation && !isRenaming) {
      setTitleDraft(activeConversation.title);
    }
  }, [activeConversation, isRenaming]);

  const startRenaming = useCallback(() => {
    setIsRenaming(true);
  }, []);

  const cancelRenaming = useCallback(() => {
    setIsRenaming(false);
    setTitleDraft(activeConversation?.title ?? '');
  }, [activeConversation?.title]);

  const commitRename = useCallback(async () => {
    if (!titleDraft.trim()) {
      setIsRenaming(false);
      setTitleDraft(activeConversation?.title ?? '');
      return;
    }
    await onRenameConversation(titleDraft.trim());
    setIsRenaming(false);
  }, [titleDraft, activeConversation?.title, onRenameConversation]);

  return {
    titleDraft,
    setTitleDraft,
    isRenaming,
    startRenaming,
    cancelRenaming,
    commitRename,
  };
}
