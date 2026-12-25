import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { UserGroupIcon } from '@heroicons/react/24/outline';
import { useEscapeLayer } from '@/components/escapeLayer';
import { AgentMark, TeamMark, useTeamIdentities } from '@/components/Identity';
import { Tooltip } from '@/components/Tooltip';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType, type NativeTeamTemplate, type NativeTeamTemplateList } from '@/shared';
import { openTeams } from '@/utils/openTeams';
import { markGettingStarted } from '@/components/GettingStarted/gettingStartedStore';
import { foldText } from '@/utils/textSearch';
import type { TeamAttachment } from '../../../types';
import { Tag } from './Tag';

interface Props {
  /** The team picked for the message being written; absent when none. */
  team?: TeamAttachment;
  onPick: (templateId: string, name: string) => void;
  onClear: () => void;
  /** The list closed from the keyboard or with a choice, and its button has the focus. */
  onClosed: () => void;
}

const NONE = '';

/** What a team is made of, in one line: its agents and how many steps it has. */
function useTeamLine() {
  const { t } = useTranslation('chat');
  return (template: NativeTeamTemplate): string => {
    const agents = template.agents.length > 0 ? template.agents.join(', ') : t('teamPicker.generalOnly');
    const steps = template.plan?.steps.length ?? 0;
    return steps > 0 ? t('teamPicker.line', { agents, count: steps }) : t('teamPicker.lineNoSteps', { agents });
  };
}

/**
 * The composer's team picker for the built-in agent: a button beside the model that names the team
 * picked for this message, and a list of the teams to pick one from, with a preview of the focused
 * team's steps. It sets the same {@link TeamAttachment} the attach menu used to, so sending, the
 * snapshot in the turn record and the refusals are unchanged; a team grants nothing. Without a team
 * to pick there is no button: the list is the one the marks of this window share.
 */
export function TeamPicker({ team, onPick, onClear, onClosed }: Props) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const describe = useTeamLine();
  const teams = useTeamIdentities();
  const rootRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const baseId = useId();
  const listId = `${baseId}-list`;
  const [open, setOpen] = useState(false);
  const [list, setList] = useState<NativeTeamTemplateList | null>(null);
  const [error, setError] = useState('');
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  useEscapeLayer(open);

  const templates = useMemo(() => list?.templates ?? [], [list]);
  const shown = useMemo(() => {
    const needle = foldText(query.trim());
    if (!needle) return templates;
    return templates.filter(template => foldText(`${template.name} ${template.description} ${template.agents.join(' ')}`).includes(needle));
  }, [templates, query]);
  // "No team" first, so Enter on an untouched list changes nothing the user did not ask for.
  const options = useMemo(() => [NONE, ...shown.map(template => template.id)], [shown]);
  const current = Math.min(active, options.length - 1);
  const focused = shown.find(template => template.id === options[current]);

  const load = useCallback(async () => {
    setError('');
    try {
      setList(await send<NativeTeamTemplateList>(MessageType.GET_NATIVE_TEAM_TEMPLATES, {}));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send]);

  const close = useCallback(() => {
    setOpen(false);
    rootRef.current?.querySelector<HTMLButtonElement>('button[aria-haspopup="listbox"]')?.focus();
    onClosed();
  }, [onClosed]);

  const toggle = () => {
    if (open) { close(); return; }
    setQuery('');
    setList(null);
    setOpen(true);
    void load();
  };

  // The teams arrive after the list opens; the active row starts on the team already picked.
  useEffect(() => {
    if (!open) return;
    const at = team ? options.indexOf(team.templateId) : 0;
    setActive(at > 0 ? at : 0);
    // Only when the list (re)loads or the query changes, not on every pick.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, list, query]);

  useEffect(() => {
    if (open) inputRef.current?.focus();
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onOutside = (event: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener('mousedown', onOutside);
    return () => document.removeEventListener('mousedown', onOutside);
  }, [open]);

  const choose = (id: string) => {
    if (id === NONE) {
      onClear();
    } else {
      const picked = templates.find(template => template.id === id);
      if (picked) {
        onPick(picked.id, picked.name);
        // The getting-started list ticks "work with a team" the first time one is picked.
        markGettingStarted('team');
      }
    }
    close();
  };

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close();
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      setActive((current + (event.key === 'ArrowDown' ? 1 : -1) + options.length) % options.length);
    } else if (event.key === 'Home' || event.key === 'End') {
      event.preventDefault();
      setActive(event.key === 'Home' ? 0 : options.length - 1);
    } else if (event.key === 'Enter' && event.target === inputRef.current) {
      event.preventDefault();
      choose(options[current]);
    }
  };

  if (!team && !open && !teams?.length) return null;
  const label = team ? team.name : t('teamPicker.label');
  const optionId = (id: string) => `${baseId}-${id || 'none'}`;
  const notice = list?.notice || error;

  return (
    <div className="relative min-w-0 shrink" ref={rootRef} data-team-picker>
      <Tooltip content={team ? t('teamPicker.chosen', { name: team.name }) : t('teamPicker.button')} placement="top">
        <Tag
          aria-haspopup="listbox"
          aria-expanded={open}
          aria-label={team ? t('teamPicker.chosen', { name: team.name }) : t('teamPicker.button')}
          onClick={toggle}
        >
          {team
            ? <TeamMark id={team.templateId} />
            : <UserGroupIcon className="h-4 w-4 shrink-0" aria-hidden="true" />}
          <span className="max-w-[10rem] truncate">{label}</span>
        </Tag>
      </Tooltip>
      {open && (
        <div
          role="group"
          aria-label={t('teamPicker.title')}
          onKeyDown={onKeyDown}
          className="absolute bottom-full start-0 z-30 mb-2 flex max-h-[70vh] w-[360px] max-w-[calc(100vw-2rem)] flex-col gap-1 overflow-hidden rounded-lg border border-border-default bg-surface-raised p-2 shadow-xl"
        >
          <input
            ref={inputRef}
            role="combobox"
            aria-expanded="true"
            aria-controls={listId}
            aria-activedescendant={optionId(options[current])}
            aria-label={t('teamPicker.filter')}
            placeholder={t('teamPicker.filter')}
            value={query}
            onChange={event => setQuery(event.target.value)}
            className="w-full rounded-md border border-border-control bg-transparent px-2 py-1 text-sm text-text-primary placeholder:text-text-tertiary focus:border-border-focus focus:outline-none"
          />
          {notice && <p role="status" className="m-0 px-1 text-xs leading-snug text-state-warning-fg">{notice}</p>}
          <div id={listId} role="listbox" aria-label={t('teamPicker.title')} className="min-h-0 overflow-y-auto">
            <div
              id={optionId(NONE)}
              role="option"
              aria-selected={!team}
              onMouseMove={() => setActive(0)}
              onMouseDown={event => event.preventDefault()}
              onClick={() => choose(NONE)}
              className={`cursor-pointer rounded-md px-2 py-1.5 text-sm text-text-primary ${current === 0 ? 'bg-surface-hover' : ''}`}
            >
              {t('teamPicker.none')}
            </div>
            {shown.map((template, index) => (
              <div
                key={template.id}
                id={optionId(template.id)}
                role="option"
                aria-selected={team?.templateId === template.id}
                onMouseMove={() => setActive(index + 1)}
                onMouseDown={event => event.preventDefault()}
                onClick={() => choose(template.id)}
                className={`flex cursor-pointer items-start gap-2 rounded-md px-2 py-1.5 ${current === index + 1 ? 'bg-surface-hover' : ''}`}
              >
                <TeamMark id={template.id} color={template.color ?? null} icon={template.icon ?? null} className="mt-px" />
                <span className="min-w-0 flex-1">
                  <span title={template.name} className="block truncate text-sm text-text-primary">{template.name}</span>
                  <span className="block truncate text-xs text-text-secondary">{describe(template)}</span>
                </span>
              </div>
            ))}
          </div>
          {list && templates.length === 0 && !list.notice && (
            <p role="status" className="m-0 px-1 py-1 text-xs text-text-secondary">{t('teamPicker.empty')}</p>
          )}
          {list && templates.length > 0 && shown.length === 0 && (
            <p role="status" className="m-0 px-1 py-1 text-xs text-text-secondary">{t('teamPicker.noMatch')}</p>
          )}
          {!list && !error && <p role="status" className="m-0 px-1 py-1 text-xs text-text-secondary">{t('teamPicker.loading')}</p>}
          {/* Always drawn at one height, so focusing a row never moves the rows under the pointer. */}
          <div data-team-preview className="h-28 shrink-0 overflow-y-auto border-t border-border-subtle px-1 pt-1.5">
            {focused && (
              <>
                <p className="m-0 text-xs font-medium text-text-secondary">{t('teamPicker.previewTitle', { name: focused.name })}</p>
                {(focused.plan?.steps.length ?? 0) === 0
                  ? <p className="m-0 mt-0.5 text-xs text-text-tertiary">{t('teamPicker.previewEmpty')}</p>
                  : (
                    <ol className="m-0 mt-0.5 list-decimal space-y-0.5 ps-5 text-xs text-text-secondary">
                      {focused.plan!.steps.map(step => (
                        <li key={step.id}>
                          {/* A step may leave its title to the lead: its agent names it then. */}
                          {step.title.trim() && <><span className="text-text-primary">{step.title}</span>{' · '}</>}
                          <AgentMark name={step.agent} className="me-1 align-[-3px]" />
                          {step.agent
                            ? <span dir="ltr">{step.agent}</span>
                            : <span>{t('teamPicker.generalAgent')}</span>}
                        </li>
                      ))}
                    </ol>
                  )}
              </>
            )}
          </div>
          <div className="border-t border-border-subtle pt-1">
            <button
              type="button"
              onClick={() => { setOpen(false); openTeams(); }}
              className="w-full rounded-md px-2 py-1.5 text-start text-sm text-text-link hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
            >
              {t('teamPicker.manage')}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

/**
 * A quiet line under the composer while a team is picked, saying what the pick will do: a team with
 * steps leads to a plan for the user to approve; one without only names the agents the lead may use.
 * The team is read again from the core, since the attachment keeps only its id and name.
 */
export function TeamHint({ team }: { team: TeamAttachment }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const [steps, setSteps] = useState<number | null>(null);
  const id = team.templateId;

  useEffect(() => {
    let current = true;
    setSteps(null);
    void (async () => {
      try {
        const answer = await send<NativeTeamTemplateList>(MessageType.GET_NATIVE_TEAM_TEMPLATES, {});
        // A team that is gone says nothing: the send is refused, and a line about it would promise a plan.
        const found = answer.templates.find(template => template.id === id);
        if (current) setSteps(found ? found.plan?.steps.length ?? 0 : null);
      } catch {
        // The line is a courtesy; without the team it says the plainer thing.
        if (current) setSteps(0);
      }
    })();
    return () => { current = false; };
  }, [send, id]);

  if (steps === null) return null;
  return (
    <p data-team-hint className="m-0 px-3 pb-1.5 text-xs text-text-tertiary">
      {steps > 0 ? t('teamPicker.hintSteps', { name: team.name }) : t('teamPicker.hintNoSteps', { name: team.name })}
    </p>
  );
}
