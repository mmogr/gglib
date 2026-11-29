import { createContext, useContext } from 'react';

/**
 * The press that wraps up the thinking of the run being read, for the reply
 * being written: offered while its model thinks and the run can be wrapped
 * up, `null` otherwise. It reaches the reply this way, as the thinking line
 * does, and never through its message.
 */
const WrapUpContext = createContext<(() => void) | null>(null);

export const WrapUpProvider = WrapUpContext.Provider;

/** The press; none outside a provider. */
export function useWrapUp(): (() => void) | null {
  return useContext(WrapUpContext);
}
