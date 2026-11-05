import type { ReactNode } from 'react';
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
import type { TFunction } from 'i18next';
import { cn } from '@/utils/cn';
import { useTranslation } from '@/i18n';
import type { StepIcon, StepResult } from './stepSummary';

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

/** The colour of the leading glyph: what the call's outcome says about it. */
export type StepTone = 'normal' | 'error' | 'progress';

export interface StepLineProps {
  icon: StepIcon;
  /** Sentence template already translated; `TARGET_MARKER` marks the target's place. */
  sentence: string;
  target: string;
  /** Hover text for the target, e.g. the full path behind a shortened one. */
  targetTitle?: string;
  detail?: string;
  stat?: { added: number; removed: number } | null;
  result: StepResult | null;
  tone: StepTone;
  expanded: boolean;
  /** The id of the detail the button opens; announced while it is open. */
  bodyId?: string;
  onToggle: () => void;
  /** Drawn before the sentence: which project the call acts in. */
  projectTag?: ReactNode;
}

/**
 * The one compact line a step draws: status glyph, the sentence with its target
 * in the code font, a quiet directory hint, edit counts and the short result.
 *
 * Shared by the Claude tool card (`ToolStep`) and the native tool card, so both
 * read the same way. This module only draws the line; what opens under it stays
 * each card's own business.
 */
export function StepLine(props: StepLineProps) {
  const { icon: iconName, sentence, target, targetTitle, detail, stat, result, tone, expanded, bodyId, onToggle, projectTag } = props;
  const { t } = useTranslation('chatTools');
  const Icon = ICONS[iconName];
  const view = result ? describeResult(result, t) : null;
  return (
    <button
      type="button"
      aria-expanded={expanded}
      aria-controls={expanded ? bodyId : undefined}
      onClick={onToggle}
      className="flex h-[34px] w-full items-center gap-2.5 px-3 text-start text-[1.0385rem] text-text-primary transition-colors hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
    >
      {/* The status mark, and the unit the fold counts as one message. */}
      <span data-message-bullet aria-hidden="true" className={cn('grid shrink-0', toneClass(tone))}>
        <Icon className="h-4 w-4" />
      </span>
      <span className="flex min-w-0 items-baseline gap-2 whitespace-nowrap">
        {projectTag && <span className="self-center">{projectTag}</span>}
        {/* The sentence and its target keep their room; the quiet detail (a directory)
            is what gives way first. */}
        <span className="min-w-0 truncate">{renderSentence(sentence, target, targetTitle)}</span>
        {detail && (
          <span dir="auto" className="min-w-0 shrink-[8] truncate text-[0.9615rem] text-text-secondary">{detail}</span>
        )}
        {stat && (
          <span dir="ltr" className="inline-flex shrink-0 gap-1.5 font-mono text-[0.923rem]">
            <span className="text-state-success-fg">{`+${stat.added}`}</span>
            <span className="text-state-error-fg">{`−${stat.removed}`}</span>
          </span>
        )}
      </span>
      {view && (
        <span
          data-step-result
          title={view.title}
          className={cn(
            'ms-auto max-w-[45%] shrink-0 truncate ps-3 text-[0.9615rem] tabular-nums',
            view.tone === 'error' ? 'text-state-error-fg' : 'text-text-secondary',
          )}
        >
          {view.text}
        </span>
      )}
      <ChevronRightIcon
        aria-hidden="true"
        className={cn(
          'h-3.5 w-3.5 shrink-0 text-text-tertiary transition-transform',
          !view && 'ms-auto',
          expanded ? 'rotate-90' : 'rtl:-scale-x-100',
        )}
      />
    </button>
  );
}

function toneClass(tone: StepTone): string {
  switch (tone) {
    case 'error':
      return 'text-state-error-fg';
    case 'progress':
      return 'text-accent-primary animate-pulse';
    default:
      return 'text-text-secondary';
  }
}

/** Splits the translated sentence at the target's marker and draws the target in the code font. */
function renderSentence(template: string, target: string, targetTitle?: string): ReactNode {
  const at = template.indexOf(TARGET_MARKER);
  if (at === -1) {
    // A sentence with no slot (or a translation that dropped it): the target, if any, follows.
    return target ? (
      <>
        {template}{' '}
        <TargetText title={targetTitle}>{target}</TargetText>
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
      {target ? <TargetText title={targetTitle}>{target}</TargetText> : null}
      {after}
    </>
  );
}

function TargetText({ children, title }: { children: ReactNode; title?: string }) {
  return (
    <b dir="ltr" title={title} className="font-mono text-[0.9615rem] font-semibold">
      {children}
    </b>
  );
}

interface ResultView {
  text: string;
  tone: 'normal' | 'error';
  title?: string;
}

/** The result words a step line ends with, from its actual outcome. */
function describeResult(result: StepResult, t: TFunction): ResultView | null {
  switch (result.kind) {
    case 'running':
      // The sentence already says "Running …": a second word at the end of the
      // row would repeat it.
      return null;
    case 'awaitingApproval':
      return { text: t('step.result.awaitingApproval'), tone: 'normal' };
    case 'awaitingAnswer':
      return { text: t('step.result.awaitingAnswer'), tone: 'normal' };
    case 'unfinished':
      return { text: t('step.result.unfinished'), tone: 'normal' };
    case 'notStarted':
      return { text: t('step.result.notStarted'), tone: 'normal' };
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

/**
 * The sentence template for a step, translated with the target's place marked.
 * Exported so a caller that describes a step elsewhere draws it the same way.
 */
export const STEP_TARGET_MARKER = TARGET_MARKER;
