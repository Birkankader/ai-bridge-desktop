import { useId, useMemo } from 'react';
import { useTranslation } from '@/i18n';
import type { NativeImageRecord, NativeToolProjection } from '@/types';
import { buildDiffCards, diffOfTexts } from '@/components/ReviewSheet/diffRows';
import { CommentableDiffCards, DiffCards } from '@/components/ReviewSheet/DiffCards';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { cn } from '@/utils/cn';
import { useInStepGroup } from './ToolRenderers/common';
import { useAwaitingApprovalToolId } from './ToolRenderers/common/awaitingApproval';
import { useChatStreamActiveOrNull } from '@/contexts/ChatStreamContext';
import { useRememberedOpen } from '../rememberedOpen';
import { describeNativeToolStep, nativeToolPath, nativeToolStatus } from './stepSummary';
import { StepLine, STEP_TARGET_MARKER } from './StepLine';
import { NativeImageAttachments } from './components/NativeImageAttachments';
import { NativeOutputPane } from './components/NativeOutputPane';
import { NativeProcessOutput } from './components/NativeProcessOutput';

const STATUS_CLASS: Record<NativeToolProjection['status'], string> = {
  running: 'bg-state-pending-bg text-state-pending-fg',
  done: 'bg-state-success-bg text-state-success-fg',
  error: 'bg-state-error-bg text-state-error-fg',
  unknown: 'bg-state-warning-bg text-state-warning-fg',
  declined: 'bg-surface-overlay text-text-secondary',
  not_started: 'bg-surface-overlay text-text-secondary',
};

function text(value: unknown): string | undefined {
  return typeof value === 'string' ? value : undefined;
}

function resultText(result: unknown): string {
  if (result === undefined) return '';
  return typeof result === 'string' ? result : JSON.stringify(result, null, 2);
}

/** A finished command's result, when it carries its output as text. */
function commandOutput(name: string, result: unknown) {
  if (name !== 'run_command' || !result || typeof result !== 'object') return null;
  const { stdout, stderr, exitCode, notice } = result as Record<string, unknown>;
  if (typeof stdout !== 'string' && typeof stderr !== 'string') return null;
  return {
    stdout: text(stdout) ?? '',
    stderr: text(stderr) ?? '',
    exitCode: typeof exitCode === 'number' ? exitCode : null,
    notice: text(notice),
  };
}

/**
 * One native tool call: the same compact line as a Claude tool step (icon, what
 * it does, the short result), opening to the full diff, command, output and the
 * raw record. Paths are relative to the project on the line; the absolute path
 * and the raw tool name stay in the details.
 */
export function NativeToolCard({ tool, timestamp, sessionId }: { tool: NativeToolProjection; timestamp?: string; sessionId?: string }) {
  const { t, i18n } = useTranslation('chat');
  const { t: tt } = useTranslation('chatTools');
  const bodyId = useId();
  const grouped = useInStepGroup();
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  const status = nativeToolStatus(tool);
  const awaitingApproval = useAwaitingApprovalToolId() === tool.toolCallId;
  // A journal restores a call that was running when the app quit with its
  // "running" status, but no run is behind it any more: the row must not claim
  // it is still running. A pending permission means a live run, even while no
  // frame streams, so that one is left alone.
  const runActive = useChatStreamActiveOrNull();
  const unfinished = runActive === false && tool.status === 'running' && !awaitingApproval;
  const [toggled, setToggled] = useRememberedOpen(tool.toolCallId);
  // A running command with output is open, so the work can be watched; it closes again when it ends
  // well, unless the reader chose otherwise.
  const watching = tool.status === 'running' && !unfinished && !!tool.liveOutput;
  const expanded = toggled ?? (status === 'error' || status === 'declined' || watching);
  const preview = tool.preview ?? {};
  const path = nativeToolPath(tool);
  const command = text(preview.command) ?? text(tool.arguments.command) ?? '';
  const before = text(preview.before);
  const after = text(preview.after);
  const diff = useMemo(
    () => (expanded && after !== undefined ? buildDiffCards(diffOfTexts(path || 'file', before ?? '', after)) : []),
    [expanded, after, before, path],
  );
  const result = resultText(tool.result);
  const output = commandOutput(tool.name, tool.result);
  const startedProcess = tool.name === 'start_process' && tool.result && typeof tool.result === 'object'
    ? text((tool.result as Record<string, unknown>).processId)
    : undefined;
  // A search's hits as title + host; each opens through the ordinary external link path, and
  // nothing opens by itself.
  const searchHits = tool.name === 'web_search' && tool.result && typeof tool.result === 'object'
    ? ((tool.result as Record<string, unknown>).results as Array<Record<string, unknown>> | undefined ?? [])
      .filter((hit) => typeof hit.url === 'string' && hit.url !== '')
    : [];
  // The screenshots a computer use call returned; the record names the stored files.
  const screenshots = tool.result && typeof tool.result === 'object'
    ? (tool.result as { images?: NativeImageRecord[] }).images ?? []
    : [];
  const summary = useMemo(() => {
    const described = describeNativeToolStep({
      tool, workingDirectory, locale: i18n.language, timestamp,
      awaitingApproval: awaitingApproval || unfinished,
    });
    return unfinished
      ? { ...described, result: { kind: 'unfinished' as const } }
      : described;
  }, [tool, workingDirectory, i18n.language, timestamp, awaitingApproval, unfinished]);

  return (
    <div
      data-native-tool
      data-status={tool.status}
      {...(path ? { 'data-file-path': path } : {})}
      className={cn(grouped ? '' : 'my-1.5 rounded-[10px] border border-border-default bg-surface-raised')}
    >
      <StepLine
        icon={summary.icon}
        sentence={tt(`step.sentence.${summary.sentence}`, { target: STEP_TARGET_MARKER })}
        target={summary.target}
        targetTitle={summary.targetTitle}
        detail={summary.detail}
        stat={summary.stat}
        result={summary.result}
        tone={awaitingApproval || unfinished ? 'normal' : status === 'error' || status === 'declined' ? 'error' : status === 'progress' ? 'progress' : 'normal'}
        expanded={expanded}
        bodyId={bodyId}
        onToggle={() => setToggled(!expanded)}
      />
      {expanded && <div id={bodyId} className="space-y-2 border-t border-border-default/50 px-3 py-2 ps-[2.25rem]">
        {/* The raw tool name and the whole path: what the line shortened. */}
        <p className="m-0 flex flex-wrap items-baseline gap-x-2 text-[0.9615rem] text-text-secondary">
          <span className="font-mono" dir="ltr">{tool.name}</span>
          {path && <span className="break-all font-mono" dir="ltr">{path}</span>}
          <span className={cn('rounded-full px-2 py-0.5 font-semibold', STATUS_CLASS[tool.status])}>
            {t(`native.toolStatus.${tool.status}`)}
          </span>
        </p>
        {diff.length > 0 && (path ? <CommentableDiffCards cards={diff} filePath={path} numbered /> : <DiffCards cards={diff} numbered />)}
        {screenshots.length > 0 && <NativeImageAttachments images={screenshots} sessionId={sessionId} />}
        {searchHits.length > 0 && (
          <ul className="m-0 list-none space-y-1 p-0">
            {searchHits.map((hit) => {
              const url = String(hit.url);
              let host = url;
              try { host = new URL(url).host || url; } catch { /* the raw URL is the host then */ }
              return (
                <li key={url} className="flex min-w-0 items-baseline gap-2">
                  <a
                    href={url}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="min-w-0 truncate text-text-primary hover:underline"
                  >
                    {typeof hit.title === 'string' && hit.title !== '' ? hit.title : url}
                  </a>
                  <span className="shrink-0 text-[0.9615rem] text-text-tertiary" dir="ltr">{host}</span>
                </li>
              );
            })}
          </ul>
        )}
        {command && (
          <pre className="m-0 max-h-64 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-base p-2 font-mono">
            {command}
          </pre>
        )}
        {output ? (
          <>
            {output.stdout && <NativeOutputPane text={output.stdout} label={t('native.commandStdout')} />}
            {output.stderr && <NativeOutputPane text={output.stderr} label={t('native.commandStderr')} />}
            {output.exitCode !== null && (
              <p className="m-0 text-[0.9615rem] text-text-secondary">
                {t('native.commandExitCode', { code: output.exitCode })}
              </p>
            )}
            {output.notice && <p className="m-0 text-[0.9615rem] text-text-secondary">{output.notice}</p>}
          </>
        ) : result ? (
          <pre className="m-0 max-h-64 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-base p-2 font-mono">
            {result}
          </pre>
        ) : null}
        {/* Until the result comes, and when it never brought the output, this is all there is. */}
        {!output && tool.liveOutput && <NativeOutputPane text={tool.liveOutput} label={t('native.liveOutput')} />}
        {startedProcess && <NativeProcessOutput sessionId={sessionId} processId={startedProcess} />}
        {tool.allowedByRule && (
          <p className="m-0 break-all text-[0.9615rem] text-text-secondary">
            {t('native.allowedByRule', { prefix: tool.allowedByRule })}
          </p>
        )}
        <details>
          <summary className="cursor-pointer text-text-tertiary">{t('native.toolRaw')}</summary>
          <pre className="mt-1 max-h-64 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-base p-2 font-mono">
            {JSON.stringify({ name: tool.name, arguments: tool.arguments, preview: tool.preview, result: tool.result }, null, 2)}
          </pre>
        </details>
      </div>}
    </div>
  );
}
