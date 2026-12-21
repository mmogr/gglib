/**
 * Verification API module.
 * A model's file check, and its update check.
 */

import { get, post } from './client';
import { HUB_READ_LIMIT_MS } from './timeLimit';
import type { ModelId } from '../types/ids';
import type { VerificationReport, UpdateCheck } from '../types/verification';

/**
 * Verify the integrity of a model by computing SHA256 hashes.
 * Progress updates are streamed via SSE (subscribe to 'verification' events).
 */
export async function verifyModel(modelId: ModelId): Promise<VerificationReport> {
  const response = await post<{ report: VerificationReport }>(
    `/api/models/${modelId}/verify`,
    {}
  );
  return response.report;
}

/**
 * A model's update check: its files compared with what its repository on
 * HuggingFace holds now, and the line that says how they differ. One request
 * to the Hub, so held to the Hub's limit.
 */
export async function checkModelUpdates(modelId: ModelId): Promise<UpdateCheck> {
  return get<UpdateCheck>(`/api/models/${modelId}/updates`, { timeoutMs: HUB_READ_LIMIT_MS });
}
