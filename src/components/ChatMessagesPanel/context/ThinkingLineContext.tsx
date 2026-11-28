import { createContext, useContext } from 'react';

/**
 * What the model of the run being read is thinking, in one line, for the
 * reply being written. It reaches the reply this way and never through its
 * message, so nothing that keeps a message keeps a line.
 */
const ThinkingLineContext = createContext<string | null>(null);

export const ThinkingLineProvider = ThinkingLineContext.Provider;

/** The line; none outside a provider. */
export function useThinkingLine(): string | null {
  return useContext(ThinkingLineContext);
}
