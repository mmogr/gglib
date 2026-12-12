/**
 * State for the diagnostics half of the System tab.
 *
 * Everything here is read together in one request, so there is one loading
 * state rather than three.
 */

import { useCallback, useEffect, useState } from 'react';
import { getDiagnostics } from '../../services/transport/api/setup';
import type { Diagnostics } from '../../types/setup';
import { formatError } from '../../utils/errors';

export interface DiagnosticsState {
  diagnostics: Diagnostics | null;
  loading: boolean;
  error: string | null;
  reload: () => Promise<void>;
}

export function useDiagnostics(): DiagnosticsState {
  const [diagnostics, setDiagnostics] = useState<Diagnostics | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(() => {
    setLoading(true);
    setError(null);
    return getDiagnostics()
      .then(setDiagnostics)
      .catch((err: unknown) => {
        setError(formatError(err));
      })
      .finally(() => setLoading(false));
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  return {
    diagnostics,
    loading,
    error,
    reload,
  };
}
