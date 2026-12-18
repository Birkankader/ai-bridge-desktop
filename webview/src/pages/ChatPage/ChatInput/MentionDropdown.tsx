import { Fragment, useEffect, useMemo, useRef } from 'react';
import { MentionResult, MentionItemType, type MentionLinkState } from './hooks/useMention';
import { ProjectTag } from '@/components/Workspaces/ProjectTag';
import type { MentionGroup } from '@/workspaces/mentionGroups';
import { addDirArg } from '@/workspaces/cliCommand';
import { useTranslation } from '@/i18n';

interface Props {
  results: MentionResult[];
  selectedIndex: number;
  isLoading: boolean;
  onHighlight?: (index: number) => void;
  onSelect: (index: number) => void;
  onClose: () => void;
  /** Where the results change project; the menu draws a header before each run. Absent: a plain list. */
  groups?: MentionGroup[];
  /** Linking an unlinked project from the menu (board 2F); absent where nothing can be linked. */
  link?: MentionLinkState | null;
  /**
   * One sentence for the foot of the menu, for a chat that cannot use linked projects (a harness): the
   * menu offers no project to link, and this says why. Absent for Claude Code.
   */
  note?: string;
}

/**
 * Render `text` with the characters at `matchIndices` (0-based, ascending —
 * as sent by the backend's fuzzy search) wrapped in a bold, accent-colored
 * span, IntelliJ Search-Everywhere style. Consecutive matched characters are
 * grouped into a single span to keep the DOM small. Falls back to plain text
 * when there are no indices (e.g. an empty query).
 */
function renderHighlightedPath(text: string, matchIndices: number[] | undefined) {
  if (!matchIndices || matchIndices.length === 0) {
    return text;
  }

  const matchSet = new Set(matchIndices);
  const segments: Array<{ chars: string; highlighted: boolean }> = [];
  for (let i = 0; i < text.length; i++) {
    const highlighted = matchSet.has(i);
    const last = segments[segments.length - 1];
    if (last && last.highlighted === highlighted) {
      last.chars += text[i];
    } else {
      segments.push({ chars: text[i], highlighted });
    }
  }

  return segments.map((segment, index) =>
    segment.highlighted ? (
      <span key={index} className="text-text-link font-semibold">
        {segment.chars}
      </span>
    ) : (
      <span key={index}>{segment.chars}</span>
    ),
  );
}

type ListFormatConstructor = new (locale: string, options: { style: string; type: string }) => { format(items: string[]): string };

/** The names joined the way the interface language writes a list ("a and b"). */
function joinNames(names: string[], language: string): string {
  const ListFormat = (Intl as unknown as { ListFormat?: ListFormatConstructor }).ListFormat;
  try {
    if (ListFormat) return new ListFormat(language, { style: 'long', type: 'conjunction' }).format(names);
  } catch {
    // an unknown language tag: fall through to the plain list
  }
  return names.join(', ');
}

export function MentionDropdown(props: Props) {
  const { results, selectedIndex, isLoading, onSelect, onClose, groups = [], link = null, note } = props;
  const { t, i18n } = useTranslation('chat');
  const { t: tw } = useTranslation('workspaces');

  const listRef = useRef<HTMLUListElement>(null);
  const groupAt = useMemo(() => new Map(groups.map(group => [group.start, group])), [groups]);

  // Scroll so the selected item is visible
  useEffect(() => {
    const list = listRef.current;
    if (!list) return;
    const selected = list.querySelector<HTMLElement>(`[data-mention-index="${selectedIndex}"]`);
    if (selected) {
      selected.scrollIntoView({ block: 'nearest' });
    }
  }, [selectedIndex]);

  return (
    <div className="flex flex-col w-full bg-surface-overlay border border-border-default rounded-md shadow-lg overflow-hidden">
      {isLoading && results.length === 0 ? (
        <div className="px-3 py-2 text-xs text-text-tertiary">{t('chatInput.mentionDropdown.searching')}</div>
      ) : results.length === 0 ? (
        <div className="px-3 py-2 text-xs text-text-tertiary">{t('chatInput.mentionDropdown.noMatchingFiles')}</div>
      ) : (
        <ul
          ref={listRef}
          className={groups.length ? 'h-[min(200px,32vh)] overflow-y-auto' : 'max-h-[200px] overflow-y-auto'}
        >
          {results.map((result, index) => {
            const group = groupAt.get(index);
            const selected = index === selectedIndex;
            return (
              <Fragment key={`${result.project?.path ?? ''}\u0000${result.relativePath}`}>
                {group && (
                  <li
                    role="presentation"
                    className={`flex items-center gap-2 px-3 pb-1 pt-2 text-xs text-text-secondary ${index > 0 ? 'mt-1 border-t border-border-default/50' : ''}`}
                  >
                    <ProjectTag name={group.project.name} colorIndex={group.project.colorIndex} title={group.project.path} />
                    <span>{group.inChat ? tw('mention.inChat') : tw('mention.notLinked')}</span>
                    <span className="ms-auto tabular-nums">{group.count}</span>
                  </li>
                )}
                <li data-mention-index={index}>
                  <button
                    type="button"
                    className={`w-full px-3 py-1.5 text-start text-xs flex items-center gap-2 ${
                      selected ? 'bg-surface-selected text-text-primary' : 'text-text-secondary hover:bg-surface-selected/60'
                    }`}
                    onMouseDown={(e) => {
                      // Must be handled on mousedown so it runs before the textarea's onBlur
                      e.preventDefault();
                      // Mouse users see the target and workspace option before linking too.
                      if (result.requiresLink && !selected && props.onHighlight) props.onHighlight(index);
                      else onSelect(index);
                    }}
                  >
                    <span className="flex-shrink-0">
                      {result.type === MentionItemType.Directory ? (
                        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                          <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/>
                        </svg>
                      ) : (
                        <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                          <path d="M13 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z"/><polyline points="13 2 13 9 20 9"/>
                        </svg>
                      )}
                    </span>
                    <span className="truncate">
                      {renderHighlightedPath(result.relativePath, result.matchIndices)}
                      {result.type === MentionItemType.Directory ? '/' : ''}
                    </span>
                    {result.requiresLink && selected && (
                      <span className="ms-auto flex shrink-0 items-center gap-1.5 font-semibold text-accent-primary-hover">
                        {link?.busy ? tw('mention.linking') : tw('mention.linkAndAdd')}
                        <kbd aria-hidden="true" className="rounded border border-border-default px-1 font-mono text-2xs font-normal text-text-secondary">Enter</kbd>
                      </span>
                    )}
                  </button>
                </li>
              </Fragment>
            );
          })}
        </ul>
      )}
      {isLoading && results.length > 0 && (
        <div className="px-3 py-1 text-xs text-text-disabled border-t border-border-default/50">
          {t('chatInput.mentionDropdown.searching')}
        </div>
      )}
      {link?.project && (
        <div data-mention-link className="order-first flex flex-col gap-2 border-b border-border-default px-3 py-2.5 text-xs text-text-secondary">
          <p className="m-0 leading-normal">{tw('mention.explain', { project: link.project.name })}</p>
          <p dir="ltr" className="m-0 break-all font-mono text-caption">
            {tw('mention.cli')} {addDirArg(link.project.path)}
          </p>
          {/* The row's mousedown must not take focus from the composer, which still holds the @ being typed. */}
          <label
            className="flex cursor-pointer items-center gap-2 text-text-primary"
            onMouseDown={(e) => e.preventDefault()}
          >
            <input
              type="checkbox"
              checked={link.saveAsWorkspace}
              onChange={(e) => link.setSaveAsWorkspace(e.target.checked)}
              className="m-0 h-4 w-4 accent-[#1F6B57]"
            />
            <span className="font-semibold">{tw('mention.saveAsWorkspace')}</span>
            <span className="truncate text-text-secondary">{joinNames(link.workspaceNames, i18n.language)}</span>
            <kbd aria-hidden="true" className="ms-auto shrink-0 rounded border border-border-default px-1 font-mono text-2xs font-normal">Alt S</kbd>
          </label>
          {link.error && <p role="alert" className="m-0 text-state-error-fg">{tw('mention.linkFailed', { error: link.error })}</p>}
        </div>
      )}
      {note && (
        <p data-mention-note className="m-0 border-t border-border-default px-3 py-2 text-xs leading-normal text-text-secondary">
          {note}
        </p>
      )}
      <button
        type="button"
        className="sr-only"
        onClick={onClose}
        aria-label={t('chatInput.mentionDropdown.closeAriaLabel')}
      />
    </div>
  );
}
