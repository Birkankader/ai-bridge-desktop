import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { ArrowLeftIcon, ChevronLeftIcon } from '@heroicons/react/24/outline';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { AgentMark, AppearancePicker } from '@/components/Identity';
import { useTranslation } from '@/i18n';
import {
  MessageType,
  parseFieldError,
  type NativeAgentDeleted,
  type NativeAgentDetail,
  type NativeAgentDraft,
  type NativeAgentSaved,
  type NativeToolCatalogue,
} from '@/shared';
import { DraftBox } from '../DraftBox';
import { draftReplaceQuestion, fillFromDraft } from '../draftFill';
import { mayLeave, setLeaveGuard } from '../leaveGuard';
import { dangerButton, field, fieldError, fieldHint, fieldLabel } from '../styles';
import { sourceOf } from './AgentCard';
import {
  MAX_DESCRIPTION,
  MAX_FILE_BYTES,
  NEW_AGENT_NAME,
  badNameChars,
  copyBase,
  copyContent,
  emptyForm,
  fieldsOf,
  formOf,
  freeAgentName,
  sameForm,
  teamsNaming,
  utf8Bytes,
  type AgentForm,
} from './agentRules';
import { NEW_AGENT_KEY, dropDraft, dropHandover, handOver, keepDraft, peekHandover, takeDraft } from './editorMemory';
import { ModelField } from './ModelField';
import { deleteQuestion, leaveQuestion, renameQuestion } from './questions';
import { ToolsField } from './ToolsField';
import type { Agents } from './useAgents';
import { Button } from '@/components/Button';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useLedgerView } from '@/hooks/useLedgerView';

const messageOf = (caught: unknown) => (caught instanceof Error ? caught.message : String(caught));
const kib = (bytes: number) => (Math.round((bytes / 1024) * 10) / 10).toString();

/** The field a refusal names, as the editor shows it: the look's two keys share one row. */
function shownField(field: string, textMode: boolean): string {
  if (textMode) return 'raw';
  return field === 'color' || field === 'icon' ? 'appearance' : field;
}

interface Props {
  /** The agent to open; null for a new one. */
  name: string | null;
  agents: Agents;
  /** To the list. The editor asks about unsaved changes before it calls this. */
  onBack: () => void;
  /** To another agent's editor (a saved new agent, a rename, a copy). */
  onOpen: (name: string, options?: { replace?: boolean }) => void;
}

/**
 * One agent: its name (the file name), when to use it, its instructions, its tools, read only and its
 * look, with the file it is written to. The user's own file is edited; the app's opens read-only with
 * Customize, a plugin's with Duplicate as your own. A file that does not load opens as text, so it can
 * be fixed here. A save sends the digest of the bytes it opened, and a file changed since is refused
 * and offered again.
 */
export function AgentEditor({ name, agents, onBack, onOpen }: Props) {
  const { t } = useTranslation('teams');
  const ledger = useLedgerView();
  const { send } = agents;
  const ids = useId();
  const { confirm, confirmDialog } = useConfirmDialog();
  const listed = useMemo(() => agents.list?.agents ?? [], [agents.list]);
  const names = useMemo(() => listed.map(agent => agent.name), [listed]);

  const [handover] = useState(() => peekHandover(name));
  const [newForm] = useState(() => emptyForm(freeAgentName(names, NEW_AGENT_NAME)));
  const [detail, setDetail] = useState<NativeAgentDetail | null>(handover?.detail ?? null);
  const [initial, setInitial] = useState<AgentForm>(handover ? formOf(handover.detail) : newForm);
  const [form, setForm] = useState<AgentForm>(initial);
  /** The text mode's text; null in the form. */
  const [raw, setRaw] = useState<string | null>(handover?.detail.problem && handover.detail.editable ? handover.detail.text : null);
  const [loadError, setLoadError] = useState('');
  const [catalogue, setCatalogue] = useState<NativeToolCatalogue | null>(null);
  const [catalogueFailed, setCatalogueFailed] = useState(false);
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});
  const [error, setError] = useState('');
  const [stale, setStale] = useState(false);
  const [note, setNote] = useState(handover?.note ?? '');
  const [restored, setRestored] = useState(false);
  const [saving, setSaving] = useState(false);
  // Set when what is on screen must not be kept as a draft (saved, deleted, or the user chose to leave).
  const keepNothing = useRef(false);

  const editable = detail === null || detail.editable;
  const textMode = raw !== null;
  const dirty = detail === null
    ? !sameForm(form, initial)
    : textMode ? raw !== (detail.text ?? '') : !sameForm(form, initial);

  /** Shows a saved agent: its form, and its text when it does not load. */
  const show = useCallback((next: NativeAgentDetail, draft?: { form: AgentForm; raw: string | null } | null) => {
    const fresh = formOf(next);
    setDetail(next);
    setInitial(fresh);
    setForm(draft ? draft.form : fresh);
    setRaw(draft ? draft.raw : next.problem && next.editable ? next.text : null);
    setFieldErrors({});
    setStale(false);
  }, []);

  useEffect(() => {
    dropHandover(name);
    if (name === null) {
      const kept = takeDraft(NEW_AGENT_KEY, null);
      if (kept) {
        setForm(kept.form);
        setRestored(true);
      }
      return;
    }
    if (handover) return;
    let current = true;
    void (async () => {
      try {
        const next = await send<NativeAgentDetail>(MessageType.GET_NATIVE_AGENT, { name });
        if (!current) return;
        const kept = takeDraft(next.name, next.sha256);
        show(next, kept);
        setRestored(Boolean(kept));
      } catch (caught) {
        if (current) setLoadError(messageOf(caught));
      }
    })();
    return () => { current = false; };
    // The editor is keyed by its agent: this runs once per agent.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    let current = true;
    send<NativeToolCatalogue>(MessageType.GET_NATIVE_TOOLS, {})
      .then(next => { if (current) setCatalogue(next); })
      .catch(() => { if (current) setCatalogueFailed(true); });
    return () => { current = false; };
  }, [send]);

  const askLeave = useCallback(async () => {
    const sure = await confirm(leaveQuestion(t));
    if (sure) keepNothing.current = true;
    return sure;
  }, [confirm, t]);
  useEffect(() => (dirty ? setLeaveGuard(askLeave) : undefined), [dirty, askLeave]);

  // Left by a way that does not ask (the rail, the palette): the changes wait for the next editor.
  const latest = useRef({ dirty, form, raw, base: detail?.sha256 ?? null, key: detail?.name ?? (name === null ? NEW_AGENT_KEY : null) });
  latest.current = { dirty, form, raw, base: detail?.sha256 ?? null, key: detail?.name ?? (name === null ? NEW_AGENT_KEY : null) };
  useEffect(() => () => {
    const last = latest.current;
    if (last.dirty && last.key !== null && !keepNothing.current) keepDraft(last.key, { base: last.base, form: last.form, raw: last.raw });
  }, []);

  const update = (patch: Partial<AgentForm>) => {
    setForm(current => ({ ...current, ...patch }));
    setNote('');
  };

  /**
   * A model's draft of a new agent: the fields still as they were take it at once; fields the user
   * already wrote are replaced only if they say so. The name is taken only while it is still the
   * one the editor offered. Nothing is saved.
   */
  const fillDraft = async (draft: NativeAgentDraft) => {
    const proposal: Partial<AgentForm> = {
      ...(draft.description ? { description: draft.description } : {}),
      ...(draft.instructions.trim() ? { instructions: draft.instructions } : {}),
      tools: draft.tools,
      readOnly: draft.readOnly,
    };
    // Read when the answer arrives: the user may have typed while the model wrote.
    const now = latest.current.form;
    const fill = fillFromDraft(now, newForm, proposal);
    let next = fill.all;
    if (fill.conflicts.length > 0) {
      const labels = fill.conflicts.map(key => t(`agents.editor.${String(key)}`));
      if (!(await confirm(draftReplaceQuestion(t, labels)))) next = fill.onlyUntouched;
    }
    const nameAsOffered = !now.name.trim() || now.name === newForm.name;
    if (nameAsOffered && draft.name) next = { ...next, name: freeAgentName(names, draft.name) };
    setForm(next);
    setFieldErrors({});
    setNote('');
  };

  /** A refusal: under its field when it names one; a file changed since it was opened is offered again. */
  const refused = async (message: string, base: string | null) => {
    const { field: named, message: sentence } = parseFieldError(message);
    if (named) {
      setFieldErrors({ [shownField(named, textMode)]: sentence });
      return;
    }
    if (base !== null && detail) {
      try {
        const now = await send<NativeAgentDetail>(MessageType.GET_NATIVE_AGENT, { name: detail.name });
        if (now.sha256 !== base) {
          setStale(true);
          return;
        }
      } catch {
        // Gone or unreadable: the core's sentence says what happened.
      }
    }
    setError(sentence);
  };

  const run = async (task: () => Promise<void>, base: string | null = null) => {
    setSaving(true);
    setError('');
    setFieldErrors({});
    setStale(false);
    setNote('');
    try {
      await task();
    } catch (caught) {
      await refused(messageOf(caught), base);
    } finally {
      setSaving(false);
    }
  };

  /**
   * A save that stays in this editor, or opens the saved agent's when its name is new here: in place
   * of this path for a first save or a rename, after it for a copy.
   */
  const saved = (answer: NativeAgentSaved, message: string, from: string | null, replace = true) => {
    agents.apply(answer.agents);
    dropDraft(from ?? NEW_AGENT_KEY);
    setRestored(false);
    if (from === answer.agent.name) {
      show(answer.agent);
      setNote(message);
      return;
    }
    keepNothing.current = true;
    handOver(answer.agent, message);
    onOpen(answer.agent.name, { replace });
  };

  const save = async () => {
    if (detail === null) {
      await run(async () => {
        const answer = await send<NativeAgentSaved>(MessageType.CREATE_NATIVE_AGENT, { name: form.name.trim(), ...fieldsOf(form) });
        saved(answer, t('agents.editor.created'), null);
      });
      return;
    }
    const base = detail.sha256;
    if (!base) return;
    const to = form.name.trim();
    const renaming = !textMode && to !== detail.name;
    if (renaming && detail.teams.length > 0 && !(await confirm(renameQuestion(t, detail, to)))) return;
    await run(async () => {
      const answer = await send<NativeAgentSaved>(MessageType.UPDATE_NATIVE_AGENT, {
        name: detail.name,
        baseDigest: base,
        ...(renaming ? { newName: to } : {}),
        ...(textMode ? { raw } : fieldsOf(form)),
      });
      const followed = answer.teams ?? [];
      const message = followed.length > 0
        ? `${t('agents.editor.saved')} ${t('agents.editor.teamsFollowed', { count: followed.length, teams: followed.map(team => team.name).join(', '), name: answer.agent.name })}`
        : t('agents.editor.saved');
      saved(answer, message, detail.name);
    }, base);
  };

  const reload = async () => {
    if (!detail) return;
    await run(async () => {
      show(await send<NativeAgentDetail>(MessageType.GET_NATIVE_AGENT, { name: detail.name }));
      setRestored(false);
    });
  };

  const discard = () => {
    // The saved state, in the mode the user is in: the text stays the text.
    if (detail) show(detail, textMode && detail.text !== null ? { form: formOf(detail), raw: detail.text } : null);
    else setForm(initial);
    setRestored(false);
    setError('');
  };

  /** The app's agent becomes the user's own file under the same name, which then replaces it. */
  const customize = async () => {
    if (!detail) return;
    const content = detail.text !== null ? { raw: detail.text } : fieldsOf(formOf(detail));
    await run(async () => {
      const answer = await send<NativeAgentSaved>(MessageType.CREATE_NATIVE_AGENT, { name: detail.name, ...content });
      saved(answer, t('agents.editor.customized'), detail.name);
    });
  };

  /** A copy under a free name, saved at once, then its editor. Unsaved changes here are asked about first. */
  const duplicate = async () => {
    if (!detail) return;
    const content = copyContent(detail);
    if (!content) return;
    if (dirty && !(await askLeave())) return;
    await run(async () => {
      const answer = await send<NativeAgentSaved>(MessageType.CREATE_NATIVE_AGENT, { name: freeAgentName(names, copyBase(detail.name)), ...content });
      saved(answer, t('agents.editor.copied', { name: detail.name }), detail.name, false);
    });
  };

  const remove = async () => {
    if (!detail) return;
    if (!(await confirm(deleteQuestion(t, detail)))) return;
    const base = detail.sha256;
    await run(async () => {
      const answer = await send<NativeAgentDeleted>(MessageType.DELETE_NATIVE_AGENT, { name: detail.name, ...(base ? { baseDigest: base } : {}) });
      agents.apply(answer.agents);
      dropDraft(detail.name);
      if (answer.restored) {
        // The app's or the plugin's agent is back under this name.
        try {
          show(await send<NativeAgentDetail>(MessageType.GET_NATIVE_AGENT, { name: detail.name }));
          setRestored(false);
          setNote(t('agents.editor.restored'));
          return;
        } catch {
          // It cannot be shown after all: the list says what there is.
        }
      }
      keepNothing.current = true;
      onBack();
    }, base);
  };

  const back = async () => {
    if (await mayLeave()) onBack();
  };

  const openFile = (type: MessageType, payload: Record<string, unknown>) => {
    send(type, payload).catch((caught: unknown) => setError(messageOf(caught)));
  };

  const backButton = ledger ? (
    <button type="button" className="board-back ledger-editor__back" aria-label={t('agents.editor.back')} onClick={() => { void back(); }}>
      <ChevronLeftIcon aria-hidden="true" className="h-3.5 w-3.5 rtl:-scale-x-100" />
      {t('tabs.agents')}
    </button>
  ) : (
    <Button variant="line" onClick={() => { void back(); }}>
      <ArrowLeftIcon aria-hidden="true" className="h-4 w-4 rtl:-scale-x-100" />
      {t('agents.editor.back')}
    </Button>
  );

  if (name !== null && !detail) {
    return (
      <div data-agent-editor={name} className={ledger ? 'ledger-editor' : 'space-y-3'}>
        {backButton}
        {loadError
          ? <p role="status" data-agent-load-error className="m-0 text-sm text-state-error-fg">{loadError}</p>
          : <p role="status" className="m-0 text-sm text-text-secondary">{t('agents.editor.loading')}</p>}
      </div>
    );
  }

  const source = detail ? detail.source : 'user';
  const sourceLine = detail === null
    ? t('agents.editor.notSaved')
    : source === 'plugin' ? t('agents.source.plugin', { plugin: detail.plugin ?? '' }) : t(`agents.source.${source}`);
  const broken = Boolean(detail?.problem);
  const unreadable = broken && detail?.text === null;
  const bad = badNameChars(form.name);
  const sameName = (other: string) => other.toLowerCase() === form.name.trim().toLowerCase();
  const nameOwner = form.name.trim() && form.name.trim() !== detail?.name ? listed.find(agent => sameName(agent.name)) : undefined;
  const takenByYours = nameOwner && sourceOf(nameOwner) === 'user';
  const replacing = nameOwner && !takenByYours ? nameOwner : undefined;
  const descriptionLength = [...form.description].length;
  const bytes = utf8Bytes(textMode ? raw ?? '' : form.instructions);
  const describe = (...parts: Array<string | false | undefined>) => parts.filter(Boolean).join(' ') || undefined;
  const listedEntry = detail ? listed.find(agent => agent.name === detail.name) : undefined;
  const usedBy = detail ? teamsNaming(agents.teams, detail.name) : [];
  const secondary = ledger ? 'quiet' as const : 'line' as const;
  const footSize = ledger ? 'sm' as const : undefined;
  const saveButton = editable && !unreadable && (
    <Button variant="primary" size={footSize} disabled={saving || (detail !== null && !dirty)} onClick={() => { void save(); }}>
      {saving ? t('agents.editor.saving') : detail === null ? t('agents.editor.create') : t('agents.editor.save')}
    </Button>
  );
  const footState = !editable
    ? t('agents.editor.footReadOnly')
    : detail === null ? t('agents.editor.notSaved') : dirty ? t('agents.editor.footDirty') : t('agents.editor.footClean');

  return (
    <div data-agent-editor={detail?.name ?? ''} className={ledger ? 'ledger-editor' : 'space-y-5'}>
      {backButton}
      {ledger ? (
        // The record's head: the mark in the margin, the file name large, where it lives, its switch.
        <div className="ledger-edh">
          <span className="ledger-edh__mg">
            <AgentMark name={form.name.trim() || detail?.name || NEW_AGENT_NAME} color={form.color} icon={form.icon} size="lg" />
          </span>
          <div className="min-w-0">
            <h2 title={detail?.name} className="ledger-edh__name">
              {detail ? <span dir="ltr">{detail.name}</span> : t('agents.editor.newTitle')}
            </h2>
            <p className="ledger-edh__src">
              {sourceLine}
              {detail?.path && <>{' · '}<span dir="ltr" className="ledger-edh__path">{detail.path}</span></>}
              {usedBy.length > 0 && ` · ${t('agents.card.usedBy', { count: usedBy.length, teams: usedBy.map(team => team.name).join(', ') })}`}
            </p>
          </div>
          {detail && !broken && (
            <label className="ledger-swl">
              <ToggleSwitch
                checked={listedEntry?.enabled ?? detail.enabled}
                disabled={agents.toggling === detail.name}
                ariaLabel={t('agents.card.switch', { name: detail.name })}
                onChange={(enabled) => { void agents.setEnabled(detail.name, enabled); }}
              />
              <span aria-hidden="true">{t('agents.editor.use')}</span>
            </label>
          )}
        </div>
      ) : (
      <div className="flex items-start gap-3">
        <AgentMark name={form.name.trim() || detail?.name || NEW_AGENT_NAME} color={form.color} icon={form.icon} size="md" className="mt-0.5" />
        <div className="min-w-0 flex-1">
          <h2 title={detail?.name} className="m-0 truncate text-start text-title font-semibold text-text-primary">
            {detail ? <span dir="ltr" className="font-mono">{detail.name}</span> : t('agents.editor.newTitle')}
          </h2>
          <p className="m-0 mt-0.5 text-xs text-text-tertiary">
            {sourceLine}
            {detail && !detail.enabled && !broken && ` · ${t('agents.editor.off')}`}
          </p>
        </div>
      </div>
      )}

      {restored && (
        <div data-agent-restored-draft role="status" className="flex flex-wrap items-center gap-2 rounded-[10px] border border-border-subtle bg-surface-raised p-3">
          <p className="m-0 min-w-0 flex-1 basis-48 text-sm text-text-primary">{t('agents.editor.draftBack')}</p>
          <Button variant="line" onClick={discard}>{t('agents.editor.discard')}</Button>
        </div>
      )}

      {detail && source === 'app' && (
        <div data-agent-source="app" className="space-y-2 rounded-[10px] border border-border-subtle bg-surface-raised p-3">
          <p className="m-0 text-sm text-text-primary">{t('agents.editor.appNote')}</p>
          <Button variant="primary" disabled={saving} onClick={() => { void customize(); }}>{t('agents.editor.customize')}</Button>
        </div>
      )}
      {detail && source === 'plugin' && (
        <div data-agent-source="plugin" className="space-y-2 rounded-[10px] border border-border-subtle bg-surface-raised p-3">
          <p className="m-0 text-sm text-text-primary">{t('agents.editor.pluginNote', { plugin: detail.plugin ?? '' })}</p>
          <Button variant="primary" disabled={saving} onClick={() => { void duplicate(); }}>{t('agents.editor.duplicateOwn')}</Button>
        </div>
      )}
      {detail && source === 'user' && detail.replaces && (
        <div data-agent-replaces={detail.replaces.source} className="flex flex-wrap items-center gap-2 rounded-[10px] border border-border-subtle bg-surface-raised p-3">
          <p className="m-0 min-w-0 flex-1 basis-48 text-sm text-text-primary">
            {detail.replaces.source === 'app'
              ? t('agents.editor.replacesApp')
              : t('agents.editor.replacesPlugin', { plugin: detail.replaces.plugin })}
          </p>
          {detail.replaces.source === 'app' && (
            <Button variant="line" disabled={saving} onClick={() => { void remove(); }}>{t('agents.editor.restore')}</Button>
          )}
        </div>
      )}
      {detail?.problem && (
        <p data-agent-problem role="status" className="m-0 text-sm text-state-warning-fg">
          {t('agents.editor.problem', { problem: t(`agents.problem.${detail.problem}`) })}
        </p>
      )}

      {detail === null && (
        <DraftBox<NativeAgentDraft> type={MessageType.WRITE_NATIVE_AGENT_DRAFT} send={send} onDrafted={fillDraft} disabled={saving} />
      )}

      {unreadable ? null : textMode ? (
        <div data-fld className="space-y-1">
          <label className={fieldLabel} htmlFor={`${ids}-raw`}>{t('agents.editor.raw')}</label>
          <textarea
            id={`${ids}-raw`}
            dir="ltr"
            rows={18}
            value={raw ?? ''}
            spellCheck={false}
            aria-describedby={describe(`${ids}-raw-hint`, fieldErrors.raw && `${ids}-raw-error`)}
            onChange={(event) => { setRaw(event.target.value); setNote(''); }}
            className={`${field} resize-y font-mono text-caption`}
          />
          <div className="flex flex-wrap justify-between gap-2">
            <p id={`${ids}-raw-hint`} className={fieldHint}>{t('agents.editor.rawHint')}</p>
            <p className={`${fieldHint} ${bytes > MAX_FILE_BYTES ? 'text-state-warning-fg' : ''}`}>{t('agents.editor.size', { used: kib(bytes), max: kib(MAX_FILE_BYTES) })}</p>
          </div>
          {fieldErrors.raw && <p id={`${ids}-raw-error`} role="status" data-field-error="raw" className={fieldError}>{fieldErrors.raw}</p>}
        </div>
      ) : (
        <div className={ledger ? 'ledger-fields' : 'space-y-4'}>
          <div data-fld>
            <label className={fieldLabel} htmlFor={`${ids}-name`}>{t('agents.editor.name')}</label>
            <input
              id={`${ids}-name`}
              dir="ltr"
              value={form.name}
              readOnly={!editable}
              spellCheck={false}
              autoComplete="off"
              aria-invalid={bad.length > 0 || Boolean(fieldErrors.name) || Boolean(takenByYours)}
              aria-describedby={describe(`${ids}-name-hint`, fieldErrors.name && `${ids}-name-error`)}
              onChange={(event) => update({ name: event.target.value })}
              className={`${field} mt-1 font-mono`}
            />
            <p id={`${ids}-name-hint`} className={`${fieldHint} ${bad.length > 0 || takenByYours ? 'text-state-warning-fg' : ''}`}>
              {bad.length > 0
                // A space would be invisible in the list, so it is drawn as the open box.
                ? t('agents.editor.nameBad', { chars: bad.map(char => (char.trim() ? char : '␣')).join(' ') })
                : takenByYours
                  ? t('agents.editor.nameTaken')
                  : replacing
                    ? sourceOf(replacing) === 'app'
                      ? t('agents.editor.nameReplacesApp')
                      : t('agents.editor.nameReplacesPlugin', { plugin: replacing.plugin ?? '' })
                    : t('agents.editor.nameHint')}
            </p>
            {fieldErrors.name && <p id={`${ids}-name-error`} role="status" data-field-error="name" className={fieldError}>{fieldErrors.name}</p>}
          </div>

          <div data-fld>
            <label className={fieldLabel} htmlFor={`${ids}-description`}>{t('agents.editor.description')}</label>
            <textarea
              id={`${ids}-description`}
              rows={2}
              value={form.description}
              readOnly={!editable}
              aria-describedby={describe(`${ids}-description-hint`, fieldErrors.description && `${ids}-description-error`)}
              // One line: the file keeps it on one line, so a new line becomes a space.
              onChange={(event) => update({ description: event.target.value.replace(/\r?\n/g, ' ') })}
              className={`${field} mt-1 resize-y`}
            />
            <div className="flex flex-wrap justify-between gap-2">
              <p id={`${ids}-description-hint`} className={fieldHint}>{t('agents.editor.descriptionHint')}</p>
              <p className={`${fieldHint} ${descriptionLength > MAX_DESCRIPTION ? 'text-state-warning-fg' : ''}`}>
                {t('agents.editor.counter', { used: descriptionLength, max: MAX_DESCRIPTION })}
              </p>
            </div>
            {fieldErrors.description && <p id={`${ids}-description-error`} role="status" data-field-error="description" className={fieldError}>{fieldErrors.description}</p>}
          </div>

          <div data-fld>
            <label className={fieldLabel} htmlFor={`${ids}-instructions`}>{t('agents.editor.instructions')}</label>
            <textarea
              id={`${ids}-instructions`}
              rows={12}
              value={form.instructions}
              readOnly={!editable}
              aria-describedby={describe(`${ids}-instructions-hint`, fieldErrors.instructions && `${ids}-instructions-error`)}
              onChange={(event) => update({ instructions: event.target.value })}
              className={`${field} mt-1 resize-y font-mono text-caption`}
            />
            <div className="flex flex-wrap justify-between gap-2">
              <p id={`${ids}-instructions-hint`} className={fieldHint}>{t('agents.editor.instructionsHint')}</p>
              <p className={`${fieldHint} ${bytes > MAX_FILE_BYTES ? 'text-state-warning-fg' : ''}`}>{t('agents.editor.size', { used: kib(bytes), max: kib(MAX_FILE_BYTES) })}</p>
            </div>
            {fieldErrors.instructions && <p id={`${ids}-instructions-error`} role="status" data-field-error="instructions" className={fieldError}>{fieldErrors.instructions}</p>}
          </div>

          <ToolsField
            value={form.tools}
            onChange={(tools) => update({ tools })}
            catalogue={catalogue}
            failed={catalogueFailed}
            disabled={!editable}
            error={fieldErrors.tools}
          />

          {ledger ? (
            <div data-fld>
              <span className="ledger-fld__label" aria-hidden="true">{t('agents.editor.readOnly')}</span>
              <label className="ledger-swl">
                <input
                  type="checkbox"
                  role="switch"
                  className="ledger-switch"
                  checked={form.readOnly}
                  disabled={!editable}
                  aria-label={t('agents.editor.readOnly')}
                  aria-describedby={`${ids}-read-only-hint`}
                  onChange={(event) => update({ readOnly: event.target.checked })}
                />
                <span id={`${ids}-read-only-hint`}>{t('agents.editor.readOnlyHint')}</span>
              </label>
              {fieldErrors.readOnly && <p role="status" data-field-error="readOnly" className={fieldError}>{fieldErrors.readOnly}</p>}
            </div>
          ) : (
          <div>
            <label className="flex items-start gap-2 text-sm text-text-primary">
              <input
                type="checkbox"
                className="mt-0.5"
                checked={form.readOnly}
                disabled={!editable}
                aria-describedby={`${ids}-read-only-hint`}
                onChange={(event) => update({ readOnly: event.target.checked })}
              />
              <span>{t('agents.editor.readOnly')}</span>
            </label>
            <p id={`${ids}-read-only-hint`} className={`${fieldHint} ps-6`}>{t('agents.editor.readOnlyHint')}</p>
            {fieldErrors.readOnly && <p role="status" data-field-error="readOnly" className={fieldError}>{fieldErrors.readOnly}</p>}
          </div>
          )}

          <ModelField
            value={form.model}
            onChange={(model) => update({ model })}
            send={send}
            disabled={!editable}
            error={fieldErrors.model}
          />

          <AppearancePicker
            kind="agent"
            defaultKey={form.name.trim() || detail?.name || NEW_AGENT_NAME}
            value={{ color: form.color, icon: form.icon }}
            onChange={(look) => update({ color: look.color, icon: look.icon })}
            disabled={!editable}
            error={fieldErrors.appearance}
          />
        </div>
      )}

      <details data-agent-file className="rounded-[10px] border border-border-subtle p-2.5">
        <summary className="cursor-pointer text-sm font-medium text-text-primary">{t('agents.editor.file')}</summary>
        <div className="mt-2 space-y-2">
          {detail?.path && (
            <div className="space-y-1.5">
              <p dir="ltr" className="m-0 break-all text-start font-mono text-xs text-text-secondary">{detail.path}</p>
              <div className="flex flex-wrap gap-2">
                <Button variant="line" onClick={() => openFile(MessageType.OPEN_FILE, { filePath: detail.path })}>{t('agents.editor.openFile')}</Button>
                <Button variant="line" onClick={() => openFile(MessageType.REVEAL_PATH, { path: detail.path })}>{t('agents.editor.reveal')}</Button>
              </div>
            </div>
          )}
          {detail === null
            ? <p className="m-0 text-xs text-text-secondary">{t('agents.editor.fileNew')}</p>
            : (
              <>
                {dirty && <p className="m-0 text-xs text-text-secondary">{t('agents.editor.fileUnsaved')}</p>}
                {detail.text !== null
                  ? <pre data-agent-file-text dir="ltr" className="m-0 max-h-80 overflow-auto whitespace-pre-wrap break-words rounded-md bg-surface-sunken p-2 text-start font-mono text-xs text-text-primary">{detail.text}</pre>
                  : <p className="m-0 text-xs text-text-secondary">{t('agents.editor.fileUnavailable')}</p>}
              </>
            )}
        </div>
      </details>

      {stale && (
        <div data-agent-stale role="status" className="flex flex-wrap items-center gap-2 rounded-[10px] border border-state-warning-border bg-state-warning-bg p-3">
          <p className="m-0 min-w-0 flex-1 basis-48 text-sm text-text-primary">{t('agents.editor.stale')}</p>
          <Button variant="line" disabled={saving} onClick={() => { void reload(); }}>{t('agents.editor.reload')}</Button>
        </div>
      )}
      {error && <p role="status" data-agent-error className="m-0 text-sm text-state-error-fg">{error}</p>}
      {note && <p role="status" data-agent-note className="m-0 text-sm text-state-success-fg">{note}</p>}

      <div data-agent-foot className={ledger ? 'ledger-edfoot' : 'flex flex-wrap items-center gap-2 border-t border-border-subtle pt-3'}>
        {ledger && <span className="ledger-edfoot__state">{footState}</span>}
        {!ledger && saveButton}
        {editable && dirty && (
          <Button variant={secondary} size={footSize} disabled={saving} onClick={discard}>{t('agents.editor.discard')}</Button>
        )}
        {detail && editable && !broken && detail.text !== null && (
          textMode
            ? <Button variant={secondary} size={footSize} disabled={saving || dirty} title={dirty ? t('agents.editor.toFormBlocked') : undefined} onClick={() => setRaw(null)}>{t('agents.editor.toForm')}</Button>
            : <Button variant={secondary} size={footSize} disabled={saving || dirty} title={dirty ? t('agents.editor.toTextBlocked') : undefined} onClick={() => setRaw(detail.text)}>{t('agents.editor.toText')}</Button>
        )}
        {detail && editable && !broken && (
          <Button variant={secondary} size={footSize} disabled={saving} onClick={() => { void duplicate(); }}>{t('agents.editor.duplicate')}</Button>
        )}
        {detail && editable && detail.replaces?.source !== 'app' && (
          <button type="button" disabled={saving} onClick={() => { void remove(); }} className={ledger ? 'ledger-edfoot__delete' : dangerButton}>{t('agents.editor.delete')}</button>
        )}
        {ledger && saveButton}
      </div>
      {confirmDialog}
    </div>
  );
}
