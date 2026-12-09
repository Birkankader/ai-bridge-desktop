import {
  ArrowDownIcon,
  ArrowUpIcon,
  BoltIcon,
  BookmarkIcon,
  BugAntIcon,
  CheckIcon,
  ChevronDoubleDownIcon,
  ChevronDoubleUpIcon,
  MinusIcon,
  Square2StackIcon,
} from '@heroicons/react/16/solid';
import { IDENTITY_TILE_CLASS } from '@/components/Identity/identityLook';
import type { IdentityColor } from '@/shared';

type Icon = typeof CheckIcon;

/**
 * What kind of issue a card is, from the type's name as Jira gives it (a server may call a type
 * anything, and its own icon needs the token, so the page never asks for it). The usual names in
 * English and Turkish are told apart; any other is a plain task tile. The name itself is always
 * written on the card too, so the tile is never the only signal.
 */
export function issueTypeLook(name: string | undefined): { color: IdentityColor; icon: Icon } {
  const type = (name ?? '').toLocaleLowerCase('en');
  if (/bug|defect|hata|incident/.test(type)) return { color: 'red', icon: BugAntIcon };
  if (/epic|destan/.test(type)) return { color: 'purple', icon: BoltIcon };
  if (/story|hikaye|hikâye|feature|improvement|iyile/.test(type)) return { color: 'green', icon: BookmarkIcon };
  if (/sub-?task|alt g/.test(type)) return { color: 'cyan', icon: Square2StackIcon };
  return { color: 'blue', icon: CheckIcon };
}

export function IssueType({ name, size = 'md' }: { name?: string; size?: 'md' | 'lg' }) {
  const look = issueTypeLook(name);
  const Glyph = look.icon;
  return (
    <span className={`board-type ${IDENTITY_TILE_CLASS[look.color]}`} title={name} aria-hidden="true" data-issue-type={look.color} data-size={size}>
      <Glyph />
    </span>
  );
}

/** A branch: the mark beside the name of the branch an issue's work is on. */
export function BranchGlyph({ size = 12, className }: { size?: number; className?: string }) {
  return (
    <svg viewBox="0 0 16 16" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" className={className}>
      <circle cx="4.5" cy="3.5" r="1.75" />
      <circle cx="4.5" cy="12.5" r="1.75" />
      <circle cx="11.5" cy="5.5" r="1.75" />
      <path d="M4.5 5.25v5.5M11.5 7.25c0 2.6-2.4 3-4.6 3.2-1 .1-2.4.2-2.4.2" />
    </svg>
  );
}

/**
 * How urgent an issue is, from the priority's name: an arrow up or down in the colour of its
 * weight, with the name beside it. A name the page does not know gets the middle mark.
 */
export function issuePriorityLook(name: string | undefined): { icon: Icon; tone: string } {
  const priority = (name ?? '').toLocaleLowerCase('en');
  if (/highest|blocker|critical|kritik|en y/.test(priority)) return { icon: ChevronDoubleUpIcon, tone: 'text-state-error-fg' };
  if (/high|major|y[üu]ksek/.test(priority)) return { icon: ArrowUpIcon, tone: 'text-state-warning-fg' };
  if (/lowest|trivial|en d/.test(priority)) return { icon: ChevronDoubleDownIcon, tone: 'text-text-tertiary' };
  if (/low|minor|d[üu][şs][üu]k/.test(priority)) return { icon: ArrowDownIcon, tone: 'text-state-info-fg' };
  return { icon: MinusIcon, tone: 'text-text-tertiary' };
}

/**
 * How urgent an issue is as a level from 0 to 4, from the priority's name: the highest is 4, the
 * lowest 0, a name the page does not know the middle.
 */
export function issuePriorityLevel(name: string | undefined): number {
  const priority = (name ?? '').toLocaleLowerCase('en');
  if (/highest|blocker|critical|kritik|en y/.test(priority)) return 4;
  if (/high|major|y[üu]ksek/.test(priority)) return 3;
  if (/lowest|trivial|en d/.test(priority)) return 0;
  if (/low|minor|d[üu][şs][üu]k/.test(priority)) return 1;
  return 2;
}

/** The Ledger view's mark of urgency: four bars lit to the priority's level, the highest in the error colour. */
export function IssuePriorityBars({ name }: { name?: string }) {
  if (!name) return null;
  const level = issuePriorityLevel(name);
  return (
    <span className="board-pri" role="img" aria-label={name} title={name} data-issue-priority data-high={level === 4 ? '' : undefined}>
      {[1, 2, 3, 4].map(bar => <i key={bar} data-on={bar <= level ? '' : undefined} />)}
    </span>
  );
}

export function IssuePriority({ name }: { name?: string }) {
  if (!name) return null;
  const look = issuePriorityLook(name);
  const Glyph = look.icon;
  return (
    <span className="inline-flex min-w-0 items-center gap-1" data-issue-priority title={name}>
      <Glyph width={12} height={12} className={`shrink-0 ${look.tone}`} aria-hidden="true" />
      <span className="truncate">{name}</span>
    </span>
  );
}
