# context

<!-- module-docs:start -->

React context for decoupled timing updates during reasoning stream. Provides a shared tick counter to `ThinkingBlock` components so they can update live duration displays without triggering a re-render of the entire message list. A second context carries the preview frames of the run being read to the reply that shows them, a third its thinking line to the reply being written, and a fourth the press that wraps up its thinking.

## Key Files

| File | Role |
|------|------|
| `ThinkingTimingContext.tsx` | Context + provider wrapping the message list; exposes tick value incremented by `useSharedTicker` |
| `RunPreviewsContext.tsx` | The frames a tool of the run being read is making, by tool call; they reach a reply this way and never through its message, so nothing that keeps a message keeps a frame |
| `ThinkingLineContext.tsx` | What the model of the run being read is thinking, in one line, for the fold of the reply being written; it reaches the reply this way and never through its message, so nothing that keeps a message keeps a line |
| `WrapUpContext.tsx` | The press that wraps up the thinking of the run being read, for the fold of the reply being written: offered while the run's stream says its model thinks and its info says it can be wrapped up, `null` otherwise |

Keeping the ticker in a dedicated context means only `ThinkingBlock` components subscribe — not the full `MessageBubbles` tree.

<!-- module-docs:end -->
