# hooks

<!-- module-docs:start -->

Custom hooks for the chat messages panel: message deletion, live timer ticks, and the title's rename field. Loading a conversation belongs to the runtime (`hooks/useGglibRuntime/useRunReader.ts`). They are called from the panel root so that state which touches the thread runtime stays in the component that owns it. `useContextReading.ts` is the exception: it reads the thread itself, from what draws it, so the root hands nothing down for it.

## Key Files

| File | Role |
|------|------|
| `useMessageDeletion.ts` | Cascade delete: asks through the one confirm sheet (`app/confirm`), saying how many messages after it go too, then deletes, reloads and resets the thread; a 409 says a reply is still being written. The question is the chat's: leaving the chat answers it no, and an answer that comes after the chat was left or turned far deletes nothing; one delete at a time |
| `useSharedTicker.ts` | Shared 1-second tick counter running only during active streaming; consumed by `ThinkingTimingContext` |
| `useTitleRename.ts` | The title's rename field: its draft, its commit and its cancel; the daemon names a chat nobody has |
| `useImageUrl.ts` | A `blob:` URL for an image: of the file the page holds, or of its bytes read from the chat's store with the page's credential; revoked when it goes |
| `usePictureRedraw.ts` | One picture drawn again on this machine: the picture and the mask of what was brushed sent, the render followed, stopped or failed, and the result stored and kept beside its source only on Keep |
| `usePictureKeeping.ts` | What the open chat's drawn pictures are fixed and redone with (none on a far chat or an unsaved one), and the chat read again once a newer picture is kept |
| `useContextReading.ts` | The open thread's context reading, for the composer's ring and an image's share of the context; null when the thread gives none |

<!-- module-docs:end -->
