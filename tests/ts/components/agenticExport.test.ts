/**
 * The agentic report's downloaded file names the build that ran it: the
 * version, and the commit beside it, since a build of `main` and the release
 * before it carry one version. The CLI's `--output` writes the same two.
 */

import { describe, it, expect } from 'vitest';
import { agenticExport, commitOf } from '../../../src/places/diagnostics/benchmarks/agenticExport';
import type { AgenticEvalReport } from '../../../src/types/benchmark';
import type { VersionDto } from '../../../src/types/generated/VersionDto';

const version = (sha: string): VersionDto =>
  ({ semver: '0.44.0', sha, fingerprint: sha, display: `0.44.0 (${sha})` }) as VersionDto;

describe('agenticExport', () => {
  const report = { model_name: 'Qwen3-4B' } as AgenticEvalReport;

  it('writes the version and the commit beside it', () => {
    expect(agenticExport(version('b0febaa93f43'), report)).toEqual({
      gglib_version: '0.44.0',
      gglib_commit: 'b0febaa93f43',
      hardware: null,
      report,
    });
  });

  it('writes a null commit for a daemon built where there was no git', () => {
    expect(agenticExport(version('unknown'), report).gglib_commit).toBeNull();
    expect(agenticExport(version('unknown'), report).gglib_version).toBe('0.44.0');
  });

  it('writes both as null when the daemon gave no version', () => {
    const got = agenticExport(null, report);
    expect([got.gglib_version, got.gglib_commit]).toEqual([null, null]);
  });

  it('takes any hex for a commit, as the Rust side does', () => {
    expect(commitOf(version('B0FEBAA93F43'))).toBe('B0FEBAA93F43');
    expect(commitOf(version('VERGEN_IDEMPOTENT_OUTPUT'))).toBeNull();
    expect(commitOf(version(''))).toBeNull();
  });
});
