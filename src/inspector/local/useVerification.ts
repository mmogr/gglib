/**
 * A model's file check and update check, held with the model rather than
 * the inspector: each model's status lives in one map here, so leaving a
 * model while its files are hashed and coming back still shows the check
 * (and its answer, when the daemon's reply lands while away), and a status
 * for one model is never read for another.
 *
 * The `verification` stream says how far a check is, for any model; it
 * moves a model that is idle or being checked, never one holding an answer,
 * so an event that arrives after the reply it belongs to cannot overwrite
 * it. A reply applies only when no later run on that model overtook it.
 * An update asks first, after either check, and then runs on the download
 * queue.
 *
 * @module inspector/local/useVerification
 */

import { useCallback, useEffect, useState, useSyncExternalStore } from 'react';
import { useConfirmContext } from '../../contexts/ConfirmContext';
import { getTransport, type UpdateCheck, type VerificationReport } from '../../services/transport';
import type { VerificationEvent } from '../../services/transport/types/events';
import { formatError } from '../../utils/errors';

export type VerifyStatus =
  | { kind: 'idle' }
  /** Files being hashed; `file` is the one now, named as the daemon names it, once the stream says. */
  | { kind: 'verifying'; file: { label: string; percent: number } | null }
  | { kind: 'verified'; report: VerificationReport }
  | { kind: 'checking' }
  | { kind: 'checked'; check: UpdateCheck }
  /** An update handed to the download queue. */
  | { kind: 'queued' }
  /** The daemon's refusal, and which check Retry asks again. */
  | { kind: 'failed'; message: string; retry: 'verify' | 'update' };

const IDLE: VerifyStatus = { kind: 'idle' };
const statuses = new Map<number, VerifyStatus>();
/** Each model's latest run: a reply from an earlier one is dropped. */
const runs = new Map<number, number>();
/** Models whose file check this window asked for and has not had answered. */
const asking = new Set<number>();
const listeners = new Set<() => void>();

function put(id: number, status: VerifyStatus): void {
  statuses.set(id, status);
  for (const listener of listeners) listener();
}

function listen(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Start a run on model `id` and return a setter that applies only while it is the latest. */
function begin(id: number, status: VerifyStatus): (next: VerifyStatus) => void {
  const run = (runs.get(id) ?? 0) + 1;
  runs.set(id, run);
  put(id, status);
  return (next) => {
    if (runs.get(id) === run) put(id, next);
  };
}

function onEvent(event: VerificationEvent): void {
  const now = statuses.get(event.modelId) ?? IDLE;
  if (now.kind !== 'idle' && now.kind !== 'verifying') return;
  if (event.type === 'verification_progress') {
    const percent = event.totalBytes > 0 ? Math.round((event.bytesProcessed / event.totalBytes) * 100) : 0;
    put(event.modelId, { kind: 'verifying', file: { label: event.shardName, percent } });
  } else if (event.type === 'verification_complete' && !asking.has(event.modelId)) {
    // A check this window did not ask for (the CLI's) has ended; its report went to whoever asked.
    put(event.modelId, IDLE);
  }
}

/** Forget every status (tests). */
export function resetVerifications(): void {
  statuses.clear();
  runs.clear();
  asking.clear();
}

async function runVerify(id: number): Promise<void> {
  // One check of a model's files at a time: the daemon refuses a second.
  if (asking.has(id)) return;
  const settle = begin(id, { kind: 'verifying', file: null });
  asking.add(id);
  try {
    settle({ kind: 'verified', report: await getTransport().verifyModel(id) });
  } catch (err) {
    settle({ kind: 'failed', message: formatError(err), retry: 'verify' });
  } finally {
    asking.delete(id);
  }
}

async function runCheck(id: number): Promise<void> {
  if (statuses.get(id)?.kind === 'checking') return;
  const settle = begin(id, { kind: 'checking' });
  try {
    settle({ kind: 'checked', check: await getTransport().checkModelUpdates(id) });
  } catch (err) {
    settle({ kind: 'failed', message: formatError(err), retry: 'update' });
  }
}

export interface Verification {
  status: VerifyStatus;
  /** An update being queued. */
  busy: boolean;
  verify: () => void;
  checkUpdates: () => void;
  /**
   * Ask, then bring the model's files up to date: `found` is the line of the
   * check that offered it, `2 files damaged` or `1 file changed`, and `retry`
   * that check.
   */
  update: (found: string, retry: 'verify' | 'update') => Promise<void>;
}

export function useVerification(modelId: number, modelName: string): Verification {
  const { confirm } = useConfirmContext();
  const status = useSyncExternalStore(listen, () => statuses.get(modelId) ?? IDLE);
  const [busyFor, setBusyFor] = useState<number | null>(null);

  useEffect(() => {
    return getTransport().subscribe('verification', onEvent);
  }, []);

  const verify = useCallback(() => void runVerify(modelId), [modelId]);
  const checkUpdates = useCallback(() => void runCheck(modelId), [modelId]);

  /** A refusal is the line's, and an answer is written only while no check started since overtook it. */
  const update = async (found: string, retry: 'verify' | 'update') => {
    const asked = await confirm({
      title: 'Update this model?',
      description:
        `${found} for "${modelName}". The files that differ, are missing or are damaged are downloaded on the ` +
        'download queue, where their progress shows and they can be cancelled. Nothing is replaced until all ' +
        'of them are in, and then the old files that no model uses are deleted.',
      confirmLabel: 'Update',
    });
    if (!asked) return;
    const run = runs.get(modelId);
    const settle = (next: VerifyStatus) => {
      if (runs.get(modelId) === run) put(modelId, next);
    };
    setBusyFor(modelId);
    try {
      await getTransport().upgradeModel(modelId);
      settle({ kind: 'queued' });
    } catch (err) {
      settle({ kind: 'failed', message: formatError(err), retry });
    } finally {
      setBusyFor(null);
    }
  };

  return { status, busy: busyFor === modelId, verify, checkUpdates, update };
}
