/**
 * The line under Details › Source that a file check or an update check
 * writes: how far the check is (the file the daemon is hashing, with a 2 px
 * bar), then its answer and the one action it offers, or the daemon's
 * refusal with Retry. An update check's answer is the daemon's line as it
 * is. A file check's answer is the daemon's verdict in its
 * word, or its line for how many files are damaged, and opens a list of every file, closed until asked, each named by
 * what it is and its health's word, a damaged file's expected and actual
 * hash on hover.
 *
 * @module inspector/local/SourceStatus
 */

import type { FC, ReactNode } from 'react';
import { Check, ChevronRight } from 'lucide-react';
import { StatusMark } from '../../components/status/StatusMark';
import { FILE_HEALTH_WORDS, VERDICT_WORDS } from '../../components/status/words';
import { Button } from '../../components/ui/Button';
import { Icon } from '../../components/ui/Icon';
import { fileName, useHost } from '../../services/hostRegistry';
import type { VerificationReport } from '../../services/transport';
import type { VerifiedFileKind } from '../../types/generated/VerifiedFileKind';
import type { Verification } from './useVerification';

/** A file named by what it is, as `VerifiedFileKind::label` names it: a shard counted over the weights alone, from 1. */
const fileLabel = (kind: VerifiedFileKind): string => {
  switch (kind.kind) {
    case 'shard':
      return `Shard ${kind.number}/${kind.of}`;
    case 'projector':
      return 'Projector';
    case 'companion':
      return 'Companion';
  }
};

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

const Action: FC<{ onClick: () => void; disabled?: boolean; children: ReactNode }> = ({ onClick, disabled, children }) => (
  <Button variant="link" size="sm" className="text-xs font-normal" onClick={onClick} disabled={disabled}>
    {children}
  </Button>
);

/** An answer that is good news: a check and the words. */
const Good: FC<{ children: ReactNode }> = ({ children }) => (
  <span className="inline-flex items-center gap-xs">
    <Icon icon={Check} size={12} className="text-success" />
    {children}
  </span>
);

const Line: FC<{ children: ReactNode }> = ({ children }) => <span className="flex flex-wrap items-baseline gap-x-sm gap-y-xs">{children}</span>;

/** Every file the check read, closed until opened from the line. */
const FileList: FC<{ report: VerificationReport }> = ({ report }) => {
  const host = useHost();
  return (
  <details className="group/files">
    <summary className="flex cursor-pointer list-none items-center gap-xs text-text-secondary [&::-webkit-details-marker]:hidden">
      <Icon icon={ChevronRight} size={12} className="group-open/files:rotate-90" />
      {plural(report.shards.length, 'file', 'files')}
    </summary>
    <ul aria-label="Files checked" className="m-0 mt-xs flex list-none flex-col gap-xs p-0">
      {report.shards.map((file) => (
        <li
          key={file.index}
          className="flex items-baseline gap-sm"
          title={file.health.type === 'corrupt' ? `Expected ${file.health.expected}\nActual ${file.health.actual}` : undefined}
        >
          <span className="shrink-0 text-text-secondary">{fileLabel(file.kind)}</span>
          <span className="min-w-0 flex-1 truncate font-mono">{fileName(file.file_path, host)}</span>
          <span className="shrink-0">{FILE_HEALTH_WORDS[file.health.type]}</span>
        </li>
      ))}
    </ul>
  </details>
  );
};

/** Bring the model up to date, for what a check found: its own line. */
const Update: FC<{ v: Verification; found: string; retry: 'verify' | 'update' }> = ({ v, found, retry }) => (
  <Action onClick={() => void v.update(found, retry)} disabled={v.busy}>
    Update…
  </Action>
);

/** The daemon's verdict in its word, or how many files are damaged in its line, with Update… for those. */
const Verified: FC<{ v: Verification; report: VerificationReport }> = ({ v, report }) => {
  const verdict = report.overall_health;
  const { damage } = report;
  return (
    <>
      <Line>
        <span role="status">
          {verdict === 'healthy' ? (
            <Good>{VERDICT_WORDS[verdict]}</Good>
          ) : (
            <StatusMark kind="attention" word={damage ?? VERDICT_WORDS[verdict]} className="text-xs text-text" />
          )}
        </span>
        {damage && <Update v={v} found={damage} retry="verify" />}
      </Line>
      <FileList report={report} />
    </>
  );
};

/** The update check's own line: good news when up to date, else an attention mark and Update…. */
const Checked: FC<{ v: Verification; status: Extract<Verification['status'], { kind: 'checked' }> }> = ({ v, status }) => {
  const { check } = status;
  if (check.up_to_date) return <Good>{check.line}</Good>;
  return (
    <Line>
      <StatusMark kind="attention" word={check.line} className="text-xs text-text" />
      <Update v={v} found={check.line} retry="update" />
    </Line>
  );
};

export const SourceStatus: FC<{ v: Verification }> = ({ v }) => {
  const { status } = v;
  switch (status.kind) {
    case 'idle':
      return null;
    case 'verifying':
      return (
        <span className="flex flex-col gap-xs" role="status">
          <StatusMark kind="changing" word={status.file ? `Checking ${status.file.label}… ${status.file.percent}%` : 'Checking files…'} className="text-xs" />
          <span
            role="progressbar"
            aria-label="Files checked"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={status.file?.percent ?? 0}
            className="h-[2px] w-[96px] overflow-hidden rounded-full bg-surface-elevated"
          >
            {/* Dynamic: the bar's fill is the file's percentage. */}
            <span className="block h-full bg-text-secondary" style={{ width: `${status.file?.percent ?? 0}%` }} />
          </span>
        </span>
      );
    case 'verified':
      return <Verified v={v} report={status.report} />;
    case 'checking':
      return <StatusMark kind="changing" word="Checking for updates…" className="text-xs" />;
    case 'checked':
      return <Checked v={v} status={status} />;
    case 'queued':
      return <span>Sent to the download queue.</span>;
    case 'failed':
      return (
        <Line>
          <span role="alert" className="flex items-baseline gap-xs">
            <StatusMark kind="failed" label="Failed" />
            {status.message}
          </span>
          <Action onClick={status.retry === 'verify' ? v.verify : v.checkUpdates}>Retry</Action>
        </Line>
      );
  }
};
