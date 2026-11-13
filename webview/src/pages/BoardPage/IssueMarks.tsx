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

export function IssueType({ name }: { name?: string }) {
  const look = issueTypeLook(name);
  const Glyph = look.icon;
  return (
    <span className={`board-type ${IDENTITY_TILE_CLASS[look.color]}`} title={name} aria-hidden="true" data-issue-type={look.color}>
      <Glyph />
    </span>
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

export function IssuePriority({ name }: { name?: string }) {
  if (!name) return null;
  const look = issuePriorityLook(name);
  const Glyph = look.icon;
  return (
    <span className="inline-flex shrink-0 items-center gap-1" data-issue-priority title={name}>
      <Glyph width={12} height={12} className={look.tone} aria-hidden="true" />
      <span>{name}</span>
    </span>
  );
}
