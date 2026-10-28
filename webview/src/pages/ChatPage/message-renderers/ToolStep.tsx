import { useId, useMemo, useState, type ReactNode } from 'react';
import {
  BoltIcon,
  ChevronRightIcon,
  ClipboardDocumentListIcon,
  CommandLineIcon,
  CpuChipIcon,
  DocumentTextIcon,
  GlobeAltIcon,
  MagnifyingGlassIcon,
  PencilSquareIcon,
  PuzzlePieceIcon,
  WrenchIcon,
} from '@heroicons/react/24/outline';
import { cn } from '@/utils/cn';
import { useTranslation } from '@/i18n';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useChatWorkspace } from '@/contexts/WorkspacesContext';
import { ProjectTag } from '@/components/Workspaces/ProjectTag';
import { placeOfToolUse } from '@/workspaces/toolPlace';
import type { ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import type { LoadedMessageDto } from '@/types';
import { InsideStepContext, StepGroupContext, useInStepGroup, type ToolStatus } from './ToolRenderers/common';
import { describeToolStep, type StepIcon, type StepResult } from './stepSummary';

const ICONS: Record<StepIcon, typeof WrenchIcon> = {
  search: MagnifyingGlassIcon,
  file: DocumentTextIcon,
  pencil: PencilSquareIcon,
  terminal: CommandLineIcon,
  globe: GlobeAltIcon,
  checklist: ClipboardDocumentListIcon,
  agent: CpuChipIcon,
  plug: PuzzlePieceIcon,
  bolt: BoltIcon,
  tool: WrenchIcon,
};

/**
 * Stands in for the target while the sentence is translated, so the target can
 * be drawn in the code font exactly where this language puts it. Not a string
 * any translation would contain.
 */
const TARGET_MARKER = '\u0000target\u0000';

interface Props {
  toolUse: ToolUseBlockDto;
  toolResult?: LoadedMessageDto;
  status: ToolStatus;
  /** The renderer's full detail, drawn when the step is open. */
  children: ReactNode;
}

function statusColor(status: ToolStatus): string {
  switch (status) {
    case 'error':
    case 'declined':
      return 'text-state-error-fg';
    case 'progress':
      return 'text-accent-primary animate-pulse';
    default:
      return 'text-text-secondary';
  }
}

/**
 * One tool call as a compact line (icon, verb, target, short result) that opens
 * to the renderer's full detail.
 *
 * Failed and declined calls open by default: what went wrong is the thing the
 * reader wants to see. Everything else starts closed; opening it shows exactly
 * what the renderer always showed. The detail is not mounted while closed, so
 * a long transcript does not pay for diffs and outputs nobody has opened.
 */
export function ToolStep({ toolUse, toolResult, status, children }: Props) {
  const { t, i18n } = useTranslation('chatTools');
  const bodyId = useId();
  const grouped = useInStepGroup();
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  const chatWorkspace = useChatWorkspace();
  const [toggled, setToggled] = useState<boolean | null>(null);
  const expanded = toggled ?? (status === 'error' || status === 'declined');

  // In a workspace the step names the project it acts in (a tag), and paths are
  // written relative to that project rather than to the main one.
  const place = useMemo(
    () => chatWorkspace && chatWorkspace.projects.length > 1
      ? placeOfToolUse(toolUse.name, toolUse.input as Record<string, unknown> | undefined, chatWorkspace.projects)
      : null,
    [chatWorkspace, toolUse.name, toolUse.input],
  );

  const summary = useMemo(
    () => describeToolStep({
      toolUse, toolResult, status, locale: i18n.language,
      workingDirectory: place?.project?.path ?? workingDirectory,
      ...(place?.hadCd ? { shortCommand: place.shortCommand } : {}),
    }),
    [toolUse, toolResult, status, workingDirectory, i18n.language, place],
  );
  const Icon = ICONS[summary.icon];
  const color = statusColor(status);

  const sentence = renderSentence(t(`step.sentence.${summary.sentence}`, { target: TARGET_MARKER }), summary.target);
  const result = describeResult(summary.result, t);

  return (
    <div
      data-tool-step
      data-status={status}
      className={cn(grouped ? '' : 'my-1.5 rounded-[10px] border border-border-default bg-surface-raised')}
    >
      <button
        type="button"
        aria-expanded={expanded}
        aria-controls={expanded ? bodyId : undefined}
        onClick={() => setToggled(!expanded)}
        className="flex h-[34px] w-full items-center gap-2.5 px-3 text-start text-[1.0385rem] text-text-primary transition-colors hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
      >
        {/* The status mark, and the unit the fold counts as one message. */}
        <span data-message-bullet aria-hidden="true" className={cn('grid shrink-0', color)}>
          <Icon className="h-4 w-4" />
        </span>
        <span className="flex min-w-0 items-baseline gap-2 whitespace-nowrap">
          {place?.project && (
            <span className="self-center">
              <ProjectTag name={place.project.name} colorIndex={place.project.colorIndex} title={place.project.path} />
            </span>
          )}
          {/* The sentence and its target keep their room; the quiet detail (a directory)
              is what gives way first. */}
          <span className="min-w-0 truncate">{sentence}</span>
          {summary.detail && (
            <span dir="auto" className="min-w-0 shrink-[8] truncate text-[0.9615rem] text-text-secondary">{summary.detail}</span>
          )}
          {summary.stat && (
            <span dir="ltr" className="inline-flex shrink-0 gap-1.5 font-mono text-[0.923rem]">
              <span className="text-state-success-fg">{`+${summary.stat.added}`}</span>
              <span className="text-state-error-fg">{`−${summary.stat.removed}`}</span>
            </span>
          )}
        </span>
        {result && (
          <span
            title={result.title}
            className={cn(
              'ms-auto max-w-[45%] shrink-0 truncate ps-3 text-[0.9615rem] tabular-nums',
              result.tone === 'error' ? 'text-state-error-fg' : 'text-text-secondary',
            )}
          >
            {result.text}
          </span>
        )}
        <ChevronRightIcon
          aria-hidden="true"
          className={cn(
            'h-3.5 w-3.5 shrink-0 text-text-tertiary transition-transform',
            !result && 'ms-auto',
            expanded ? 'rotate-90' : 'rtl:-scale-x-100',
          )}
        />
      </button>
      {expanded && (
        <div id={bodyId} className="border-t border-border-subtle px-3 pb-2 pt-2 ps-[2.25rem]">
          <StepGroupContext.Provider value={false}>
            <InsideStepContext.Provider value>{children}</InsideStepContext.Provider>
          </StepGroupContext.Provider>
        </div>
      )}
    </div>
  );
}

/** Splits the translated sentence at the target's marker and draws the target in the code font. */
function renderSentence(template: string, target: string): ReactNode {
  const at = template.indexOf(TARGET_MARKER);
  if (at === -1) {
    // A sentence with no slot (or a translation that dropped it): the target, if any, follows.
    return target ? (
      <>
        {template}{' '}
        <TargetText>{target}</TargetText>
      </>
    ) : (
      template
    );
  }
  const before = template.slice(0, at);
  const after = template.slice(at + TARGET_MARKER.length);
  return (
    <>
      {before}
      {target ? <TargetText>{target}</TargetText> : null}
      {after}
    </>
  );
}

function TargetText({ children }: { children: ReactNode }) {
  return (
    <b dir="ltr" className="font-mono text-[0.9615rem] font-semibold">
      {children}
    </b>
  );
}

interface ResultView {
  text: string;
  tone: 'normal' | 'error';
  title?: string;
}

function describeResult(result: StepResult, t: (key: string, options?: Record<string, unknown>) => string): ResultView | null {
  switch (result.kind) {
    case 'running':
      return { text: t('step.result.running'), tone: 'normal' };
    case 'noResult':
      return { text: t('step.result.noResult'), tone: 'normal' };
    case 'declined':
      return { text: t('step.result.declined'), tone: 'error' };
    case 'failed': {
      const label = t('step.result.failed');
      return { text: result.detail ? `${label}: ${result.detail}` : label, tone: 'error', title: result.detail || undefined };
    }
    case 'applied':
      return { text: result.time ? t('step.result.appliedAt', { time: result.time }) : t('step.result.applied'), tone: 'normal' };
    case 'text':
      return { text: t(`step.result.${result.key}`, result.values), tone: 'normal' };
    case 'time':
      return result.time ? { text: result.time, tone: 'normal' } : null;
  }
}
