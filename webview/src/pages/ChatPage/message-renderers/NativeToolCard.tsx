import { useId, useMemo } from 'react';
import { useTranslation } from '@/i18n';
import type { NativeImageRecord, NativeToolProjection } from '@/types';
import { buildDiffCards, diffOfTexts } from '@/components/ReviewSheet/diffRows';
import { CommentableDiffCards, DiffCards } from '@/components/ReviewSheet/DiffCards';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { cn } from '@/utils/cn';
import { useInStepGroup } from './ToolRenderers/common';
import { useAwaitingApprovalToolId } from './ToolRenderers/common/awaitingApproval';
import { usePromptOwnedToolId } from './ToolRenderers/common/promptOwned';
import { useChatStreamActiveOrNull } from '@/contexts/ChatStreamContext';
import { useRememberedOpen } from '../rememberedOpen';
import { describeNativeToolStep, nativeToolPath, nativeToolStatus } from './stepSummary';
import { ledgerVerbKey, StepLine, STEP_TARGET_MARKER } from './StepLine';
import { useLedgerView } from '@/hooks/useLedgerView';
import { NativeImageAttachments } from './components/NativeImageAttachments';
import { NativeOutputPane } from './components/NativeOutputPane';
import { OutputPeek } from './components/OutputPeek';
import { NativeProcessOutput } from './components/NativeProcessOutput';
import { hasWebSearchResult, WebSearchResult } from './WebSearchResult';
import { CheckIcon, ClipboardDocumentIcon, DocumentMagnifyingGlassIcon } from '@heroicons/react/20/solid';
import { useCopyToClipboard } from './hooks/useCopyToClipboard';
import { showChangesInDock } from '../changes/changesDock';

const CARD_ACTION = 'inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-body-sm text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';

/** A command as it ran, with a button that copies it, so it can be run again in a terminal. */
function CommandBlock({ command }: { command: string }) {
  const { t } = useTranslation('chat');
  const { copied, copy } = useCopyToClipboard();
  return (
    <div className="relative">
      <pre className="m-0 max-h-64 overflow-auto whitespace-pre-wrap break-all rounded border border-border-subtle bg-surface-base p-2 pe-9 font-mono">
        {command}
      </pre>
      <button type="button" onClick={() => void copy(command)} aria-label={t(copied ? 'native.commandCopied' : 'native.copyCommand')}
        title={t(copied ? 'native.commandCopied' : 'native.copyCommand')} className={cn(CARD_ACTION, 'absolute end-1 top-1')}>
        {copied ? <CheckIcon className="h-3.5 w-3.5" aria-hidden="true" /> : <ClipboardDocumentIcon className="h-3.5 w-3.5" aria-hidden="true" />}
      </button>
    </div>
  );
}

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
  // A step of the Ledger view is a line of the record, never a card.
  const ledger = useLedgerView();
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  const status = nativeToolStatus(tool);
  // An `ask_user` call whose question card is open waits on the user's answer, as a
  // permission card's call waits on approval.
  const awaitingAnswer = usePromptOwnedToolId() === tool.toolCallId && tool.status === 'running';
  const awaitingApproval = useAwaitingApprovalToolId() === tool.toolCallId || awaitingAnswer;
  // A journal restores a call that was running when the app quit with its
  // "running" status, but no run is behind it any more: the row must not claim
  // it is still running. A pending permission or question means a live run, even
  // while no frame streams, so that one is left alone.
  const runActive = useChatStreamActiveOrNull();
  const unfinished = runActive === false && tool.status === 'running' && !awaitingApproval;
  const [toggled, setToggled] = useRememberedOpen(tool.toolCallId);
  // Every step starts closed, a failed one too: its line says so. A running command shows the last
  // lines it printed under its line, so the work can be watched without opening it.
  const expanded = toggled ?? false;
  const watched = tool.status === 'running' && !unfinished ? tool.liveOutput : undefined;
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
  const searchResult = tool.name === 'web_search' && hasWebSearchResult(tool.result)
    ? tool.result as Record<string, unknown>
    : null;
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
      : awaitingAnswer
        ? { ...described, result: { kind: 'awaitingAnswer' as const } }
        : described;
  }, [tool, workingDirectory, i18n.language, timestamp, awaitingApproval, awaitingAnswer, unfinished]);
  // The ledger names a delegated task by who does it and what, as its other lines name a file; the
  // generic line would name the tool.
  const delegated = ledger && tool.name === 'delegate_task'
    ? { agent: text(tool.arguments.agent), title: text(tool.arguments.title) }
    : null;

  return (
    <div
      data-native-tool
      data-status={tool.status}
      {...(path ? { 'data-file-path': path } : {})}
      className={cn(grouped || ledger ? '' : 'my-1.5 rounded-[10px] border border-border-default bg-surface-raised')}
    >
      <StepLine
        verb={ledgerVerbKey(summary.sentence, tool.name)}
        icon={summary.icon}
        sentence={tt(`step.sentence.${summary.sentence}`, { target: STEP_TARGET_MARKER })}
        target={delegated ? delegated.agent || delegated.title || summary.target : summary.target}
        targetTitle={summary.targetTitle}
        detail={delegated?.agent ? delegated.title ?? '' : summary.detail}
        stat={summary.stat}
        result={summary.result}
        tone={awaitingApproval || unfinished ? 'normal' : status === 'error' || status === 'declined' ? 'error' : status === 'progress' ? 'progress' : 'normal'}
        expanded={expanded}
        bodyId={bodyId}
        onToggle={() => setToggled(!expanded)}
      />
      {!expanded && !ledger && (output || watched) && (
        <OutputPeek text={output ? (output.stdout.trim() ? output.stdout : output.stderr) : watched ?? ''} onOpen={() => setToggled(true)} />
      )}
      {expanded && <div id={bodyId} data-step-detail className="space-y-2 border-t border-border-default/50 px-3 py-2 ps-[2.25rem]">
        {/* The raw tool name and the whole path: what the line shortened. */}
        <p className="m-0 flex flex-wrap items-baseline gap-x-2 text-body-sm text-text-secondary">
          <span className="font-mono" dir="ltr">{tool.name}</span>
          {path && <span className="break-all font-mono" dir="ltr">{path}</span>}
          <span className={cn('rounded-full px-2 py-0.5 font-semibold', STATUS_CLASS[tool.status])}>
            {t(`native.toolStatus.${tool.status}`)}
          </span>
        </p>
        {/* An edit that landed is one of the conversation's changes: the Changes tab shows it with
            the rest, where it can be reviewed and reverted. */}
        {diff.length > 0 && path && tool.status === 'done' && (
          <button type="button" onClick={() => showChangesInDock({ focusPath: path })} className={CARD_ACTION}>
            <DocumentMagnifyingGlassIcon className="h-3.5 w-3.5" aria-hidden="true" />
            {t('native.openInChanges')}
          </button>
        )}
        {diff.length > 0 && (path ? <CommentableDiffCards cards={diff} filePath={path} numbered /> : <DiffCards cards={diff} numbered />)}
        {screenshots.length > 0 && <NativeImageAttachments images={screenshots} sessionId={sessionId} />}
        {searchResult && <WebSearchResult result={searchResult} />}
        {command && <CommandBlock command={command} />}
        {output ? (
          <>
            {output.stdout && <NativeOutputPane text={output.stdout} label={t('native.commandStdout')} />}
            {output.stderr && <NativeOutputPane text={output.stderr} label={t('native.commandStderr')} />}
            {output.exitCode !== null && (
              <p className="m-0 text-body-sm text-text-secondary">
                {t('native.commandExitCode', { code: output.exitCode })}
              </p>
            )}
            {output.notice && <p className="m-0 text-body-sm text-text-secondary">{output.notice}</p>}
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
          <p className="m-0 break-all text-body-sm text-text-secondary">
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
