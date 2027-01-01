/**
 * The file the agentic report downloads, in the shape
 * `gglib benchmark agentic --output` writes, so the two compare.
 *
 * `gglib_version` is the bare version and `gglib_commit` the commit the
 * daemon was built from: a build of `main` and the release before it carry
 * one version, and the commit is what tells their files apart. A failed
 * `/api/version` lookup leaves both null. `hardware` stays null: nothing
 * fetches a snapshot on this surface yet.
 */

import type { AgenticEvalReport } from '../../../types/benchmark';
import type { VersionDto } from '../../../types/generated/VersionDto';

/**
 * The commit `version` names, or null when the daemon was built where there
 * was no git. `sha` is a commit when it is hex, which the marker for "no
 * commit" is not (gglib-build-info); the CLI writes null then too.
 */
export function commitOf(version: VersionDto | null): string | null {
  return version && /^[0-9a-f]+$/i.test(version.sha) ? version.sha : null;
}

export function agenticExport(version: VersionDto | null, report: AgenticEvalReport) {
  return {
    gglib_version: version?.semver ?? null,
    gglib_commit: commitOf(version),
    hardware: null,
    report,
  };
}
