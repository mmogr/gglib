import { FC, ReactNode } from 'react';
import { Input } from '../../ui/Input';
import { Menu, type MenuItem } from '../../ui/Menu';

interface ChatPanelHeaderProps {
  title: string;
  isRenaming: boolean;
  titleDraft: string;
  onStartRename: () => void;
  onChangeTitleDraft: (value: string) => void;
  onCommitRename: () => void;
  onCancelRename: () => void;
  /** Open the system prompt's editor above the first turn. */
  onEditSystemPrompt: () => void;
  onClearConversation: () => Promise<void>;
  onExportConversation: () => void;
  onDeleteConversation: () => void;
  /** Under the title: the system prompt's line, or its editor. */
  children?: ReactNode;
  /** A chat this page reads but does not change: the title alone, no ▾. */
  readOnly?: boolean;
}

const TITLE = 'text-base font-semibold leading-tight';

/**
 * The chat's head: its title (16/600), which is the menu button for what
 * changes the chat: Rename · System prompt… · Export · Start over (same
 * prompt)… — Delete…. A far chat is changed only on its own machine, so its
 * title is plain text.
 */
export const ChatPanelHeader: FC<ChatPanelHeaderProps> = ({
  title,
  isRenaming,
  titleDraft,
  onStartRename,
  onChangeTitleDraft,
  onCommitRename,
  onCancelRename,
  onEditSystemPrompt,
  onClearConversation,
  onExportConversation,
  onDeleteConversation,
  children,
  readOnly = false,
}) => {
  const items: MenuItem[] = [
    { label: 'Rename', onPick: onStartRename },
    { label: 'System prompt…', onPick: onEditSystemPrompt },
    { label: 'Export', onPick: onExportConversation },
    { label: 'Start over (same prompt)…', onPick: () => void onClearConversation() },
    { label: 'Delete…', onPick: onDeleteConversation, danger: true, gapBefore: true },
  ];
  return (
    <div data-head className="flex flex-col gap-sm">
      <div className="flex flex-wrap items-center gap-sm min-w-0">
        {isRenaming ? (
          <Input
            aria-label="Conversation title"
            className={`${TITLE} bg-background border border-border rounded-sm py-xs px-sm text-text min-w-[150px]`}
            value={titleDraft}
            autoFocus
            onChange={(e) => onChangeTitleDraft(e.target.value)}
            onBlur={onCommitRename}
            onKeyDown={(e) => {
              if (e.key === 'Enter') onCommitRename();
              else if (e.key === 'Escape') onCancelRename();
            }}
          />
        ) : readOnly ? (
          <h2 className={`${TITLE} m-0 min-w-0 break-words`}>{title}</h2>
        ) : (
          <h2 className="m-0 min-w-0">
            <Menu
              label={<span className={`${TITLE} text-text break-words text-left`}>{title}</span>}
              items={items}
              align="start"
              className="h-auto px-0 hover:bg-transparent"
            />
          </h2>
        )}
      </div>
      {children}
    </div>
  );
};
