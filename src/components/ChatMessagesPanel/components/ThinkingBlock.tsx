import React, { useId, useState, type ReactNode } from 'react';
import { ChevronRight, SkipForward } from 'lucide-react';
import ReactMarkdown from 'react-markdown';
import type { Components } from 'react-markdown';
import remarkGfm from 'remark-gfm';
import rehypeHighlight from 'rehype-highlight';
import { cn } from '../../../utils/cn';
import { Button } from '../../ui/Button';
import { Icon } from '../../ui/Icon';
import { useThinkingTiming } from '../context/ThinkingTimingContext';
import { foldSummary } from '../../../readings/turnFigures';

/** One message of the reply the fold is over, and its thinking time once saved. */
export interface FoldSegment {
  /** The message's id, for the timing tracker. */
  messageId: string;
  /** Its thinking time from its saved row, or null if not saved yet. */
  durationSeconds: number | null;
}

interface ThinkingBlockProps {
  /** The messages of the reply, one per round of tool calls, in order. */
  segments: readonly FoldSegment[];
  /** The reasoning text; empty for a reply that called tools without it. */
  thinking: string;
  /** Whether thinking is still in progress (streaming) */
  isStreaming?: boolean;
  /** What the model is thinking, in one line, while it thinks; shown only while the fold is closed. */
  line?: string | null;
  /** Open until the person chooses: while a running tool call says how far it has got. */
  defaultExpanded?: boolean;
  /** How many tools the reply called, for the summary. */
  toolCalls?: number;
  /** Whether a person wrapped up the reply's thinking: the summary says so. */
  wrappedUp?: boolean;
  /**
   * Wrap up the thinking now, offered as a button while the model thinks;
   * absent when it cannot be, or is not thinking.
   */
  onWrapUp?: (() => void) | null;
  /** The rows of those calls, under the reasoning. */
  children?: ReactNode;
}

// react-markdown draws a block as <pre><code>, and says nothing else of
// which code is inline: the <pre> is the block, and <code> alone is inline.
const COMPONENTS: Partial<Components> = {
  pre: ({ children }) => (
    <pre className="my-sm p-sm text-xs font-mono bg-surface rounded-base overflow-x-auto [&_code]:bg-transparent! [&_code]:p-0!">
      {children}
    </pre>
  ),
  code: ({ className, children, node: _node, ...rest }) => (
    <code className={cn('py-[1px] px-[5px] text-xs font-mono bg-surface rounded-sm', className)} {...rest}>
      {children}
    </code>
  ),
};

/**
 * A reply's fold: one 12 px line, `▸ Thought for 3 s · 2 tool calls`,
 * that opens in place onto the reasoning and one row per tool call. Its
 * time is the sum of each message's: the saved row's, else the timing
 * tracker's, and while the reply thinks the live elapsed time of the one
 * thinking ("Thinking… 4.2 s"). It is closed, while the reply arrives and
 * after, and open while a running tool call says how far it has got,
 * unless the person has chosen. Closed while the model
 * thinks, it says after the seconds what the model is thinking, in one
 * line; open, it shows the thinking itself and no line. While the model
 * thinks and the run can be wrapped up, a "Wrap up thinking" button beside
 * it ends that thinking; a reply whose thinking was wrapped up says so.
 */
const ThinkingBlock: React.FC<ThinkingBlockProps> = ({
  segments,
  thinking,
  isStreaming = false,
  line = null,
  defaultExpanded = false,
  toolCalls = 0,
  wrappedUp = false,
  onWrapUp = null,
  children,
}) => {
  const [choice, setChoice] = useState<boolean | null>(null);
  const expanded = choice ?? defaultExpanded;
  const bodyId = useId();
  const timing = useThinkingTiming();

  // Each message's time: the transcript's, else the tracker's once its
  // thinking ended, else, while the reply thinks, how long it has so far.
  // The tick is read so that every tick draws the seconds again.
  const tracker = timing?.timingTracker ?? null;
  void timing?.tick;
  let seconds: number | null = null;
  for (const { messageId, durationSeconds } of segments) {
    const live = isStreaming ? (tracker?.getElapsedMs(messageId, 0) ?? null) : null;
    const own = durationSeconds ?? tracker?.getDurationSec(messageId, 0) ?? (live != null ? live / 1000 : null);
    if (own != null) seconds = (seconds ?? 0) + own;
  }

  const shownLine = isStreaming && !expanded ? line : null;
  const summary = foldSummary({ thinking: !!thinking, live: isStreaming, seconds, toolCalls, line: shownLine, wrappedUp });
  const offered = isStreaming && onWrapUp ? onWrapUp : null;

  return (
    <div className="flex flex-col">
      <div className="flex items-center gap-sm min-w-0">
        <Button
          variant="ghost"
          size="sm"
          className="self-start max-w-full h-auto gap-xs px-0 py-[2px] text-left text-xs font-normal text-text-muted tabular-nums hover:bg-transparent hover:text-text-secondary"
          aria-expanded={expanded}
          aria-controls={bodyId}
          leftIcon={<Icon icon={ChevronRight} size={12} className={cn('transition-transform duration-150', expanded && 'rotate-90')} />}
          onClick={() => setChoice(!expanded)}
        >
          {summary}
        </Button>
        {offered && (
          <Button
            variant="outline"
            size="sm"
            className="shrink-0 h-auto px-sm py-[2px] text-xs"
            leftIcon={<Icon icon={SkipForward} size={12} />}
            onClick={offered}
          >
            Wrap up thinking
          </Button>
        )}
      </div>
      <div id={bodyId} hidden={!expanded} className="mt-xs pl-base flex flex-col gap-sm">
        {thinking && (
          <div className="text-sm leading-[1.5] text-text-muted [&_p]:my-sm [&_p:first-child]:mt-0 [&_p:last-child]:mb-0 [&_ul]:my-sm [&_ul]:pl-lg [&_ol]:my-sm [&_ol]:pl-lg">
            <ReactMarkdown remarkPlugins={[remarkGfm]} rehypePlugins={[rehypeHighlight]} components={COMPONENTS}>
              {thinking}
            </ReactMarkdown>
          </div>
        )}
        {children}
      </div>
    </div>
  );
};

export default ThinkingBlock;
