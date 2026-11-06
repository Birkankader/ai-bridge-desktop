import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { ArrowLeftIcon } from '@heroicons/react/24/outline';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { useStartSkillChat } from '@/hooks/useStartSkillChat';
import { useTranslation } from '@/i18n';
import {
  MessageType,
  parseFieldError,
  type NativeSkillDeleted,
  type NativeSkillDetail,
  type NativeSkillDraft,
  type NativeSkillSaved,
} from '@/shared';
import { DraftBox } from '../DraftBox';
import { draftReplaceQuestion, fillFromDraft } from '../draftFill';
import { badNameChars, freeFileName, kib, utf8Bytes } from '../fileNames';
import { mayLeave, setLeaveGuard } from '../leaveGuard';
import { dangerButton, field, fieldError, fieldHint, fieldLabel, primaryButton, quietButton } from '../styles';
import { AllowedToolsField } from './AllowedToolsField';
import { skillSource } from './SkillCard';
import { SkillFiles } from './SkillFiles';
import { SkillPreview } from './SkillPreview';
import { duplicateSkill } from './duplicateSkill';
import { skillDeleteQuestion, skillLeaveQuestion, skillRenameQuestion } from './skillQuestions';
import {
  ARGUMENTS,
  DEFAULT_SKILL_LIMITS,
  MAX_ARGUMENT_HINT,
  MAX_SKILL_DESCRIPTION,
  NEW_SKILL_NAME,
  emptySkillForm,
  hasControlChars,
  sameSkillForm,
  skillFieldsOf,
  skillFilePath,
  skillFileBytes,
  skillFormOf,
  type SkillForm,
} from './skillRules';
import {
  NEW_SKILL_KEY,
  dropSkillDraft,
  dropSkillHandover,
  handOverSkill,
  keepSkillDraft,
  peekSkillHandover,
  takeSkillDraft,
} from './skillMemory';
import type { Skills } from './useSkills';

const messageOf = (caught: unknown) => (caught instanceof Error ? caught.message : String(caught));

/** The field a refusal names, as the editor shows it: the two ways to start it share one row. */
function shownField(named: string, textMode: boolean): string {
  if (textMode) return 'raw';
  return named === 'modelInvocable' || named === 'userInvocable' ? 'invocation' : named;
}

/** Why Try it is off, beyond the new chat's own reasons. */
type TryBlock = 'noProject' | 'notBuiltIn' | 'unsaved' | 'changed' | 'off' | 'noCommand' | null;

interface Props {
  /** The skill to open; null for a new one. */
  name: string | null;
  skills: Skills;
  /** To the list. The editor asks about unsaved changes before it calls this. */
  onBack: () => void;
  /** To another skill's editor (a saved new skill, a rename, a copy). */
  onOpen: (name: string, options?: { replace?: boolean }) => void;
}

/**
 * One skill: its name (the folder's and the frontmatter's), its description, its instructions, who
 * can start it, its argument hint and allowed tools, its own files, a preview and Try it. The
 * user's own skill is edited; the app's opens read-only with Customize, a plugin's with Duplicate as
 * your own. A `SKILL.md` that does not load opens as text, so it can be fixed here. A save sends the
 * digest of the bytes it opened, and a file changed since is refused and offered again.
 */
export function SkillEditor({ name, skills, onBack, onOpen }: Props) {
  const { t } = useTranslation('teams');
  const { send } = skills;
  const ids = useId();
  const { confirm, confirmDialog } = useConfirmDialog();
  const { block: startBlock, start: startChat } = useStartSkillChat();
  const listed = useMemo(() => skills.list?.skills ?? [], [skills.list]);
  const names = useMemo(() => listed.map(skill => skill.name), [listed]);

  const [handover] = useState(() => peekSkillHandover(name));
  const [newForm] = useState(() => emptySkillForm(freeFileName(names, NEW_SKILL_NAME)));
  const [detail, setDetail] = useState<NativeSkillDetail | null>(handover?.detail ?? null);
  const [initial, setInitial] = useState<SkillForm>(handover ? skillFormOf(handover.detail) : newForm);
  const [form, setForm] = useState<SkillForm>(initial);
  /** The text mode's text; null in the form. */
  const [raw, setRaw] = useState<string | null>(handover?.detail.problem && handover.detail.editable ? handover.detail.text : null);
  const [loadError, setLoadError] = useState('');
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});
  const [error, setError] = useState('');
  const [stale, setStale] = useState(false);
  const [note, setNote] = useState(handover?.note ?? '');
  const [restored, setRestored] = useState(false);
  const [saving, setSaving] = useState(false);
  const [fileDirty, setFileDirty] = useState(false);
  // Set when what is on screen must not be kept as a draft (saved, deleted, or the user chose to leave).
  const keepNothing = useRef(false);

  const editable = detail === null || detail.editable;
  const textMode = raw !== null;
  const dirty = detail === null
    ? !sameSkillForm(form, initial)
    : textMode ? raw !== (detail.text ?? '') : !sameSkillForm(form, initial);

  /** Shows a saved skill: its form, and its text when it does not load. */
  const show = useCallback((next: NativeSkillDetail, draft?: { form: SkillForm; raw: string | null } | null) => {
    const fresh = skillFormOf(next);
    setDetail(next);
    setInitial(fresh);
    setForm(draft ? draft.form : fresh);
    setRaw(draft ? draft.raw : next.problem && next.editable ? next.text : null);
    setFieldErrors({});
    setStale(false);
  }, []);

  useEffect(() => {
    dropSkillHandover(name);
    if (name === null) {
      const kept = takeSkillDraft(NEW_SKILL_KEY, null);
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
        const next = await send<NativeSkillDetail>(MessageType.GET_NATIVE_SKILL, { name });
        if (!current) return;
        const kept = takeSkillDraft(next.name, next.sha256);
        show(next, kept);
        setRestored(Boolean(kept));
      } catch (caught) {
        if (current) setLoadError(messageOf(caught));
      }
    })();
    return () => { current = false; };
    // The editor is keyed by its skill: this runs once per skill.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const askLeave = useCallback(async () => {
    const sure = await confirm(skillLeaveQuestion(t));
    if (sure) keepNothing.current = true;
    return sure;
  }, [confirm, t]);
  useEffect(() => (dirty || fileDirty ? setLeaveGuard(askLeave) : undefined), [dirty, fileDirty, askLeave]);

  // Left by a way that does not ask (the rail, the palette): the changes wait for the next editor.
  const keyOf = (shown: NativeSkillDetail | null) => shown?.name ?? (name === null ? NEW_SKILL_KEY : null);
  const latest = useRef({ dirty, form, raw, base: detail?.sha256 ?? null, key: keyOf(detail) });
  latest.current = { dirty, form, raw, base: detail?.sha256 ?? null, key: keyOf(detail) };
  useEffect(() => () => {
    const last = latest.current;
    if (last.dirty && last.key !== null && !keepNothing.current) keepSkillDraft(last.key, { base: last.base, form: last.form, raw: last.raw });
  }, []);

  const update = (patch: Partial<SkillForm>) => {
    setForm(current => ({ ...current, ...patch }));
    setNote('');
  };

  /**
   * A model's draft of a new skill: the fields still as they were take it at once; fields the user
   * already wrote are replaced only if they say so. The name is taken only while it is still the
   * one the editor offered. Nothing is saved.
   */
  const fillDraft = async (draft: NativeSkillDraft) => {
    const proposal: Partial<SkillForm> = {
      ...(draft.description ? { description: draft.description } : {}),
      ...(draft.instructions.trim() ? { instructions: draft.instructions } : {}),
      ...(draft.argumentHint ? { argumentHint: draft.argumentHint } : {}),
    };
    // Read when the answer arrives: the user may have typed while the model wrote.
    const now = latest.current.form;
    const fill = fillFromDraft(now, newForm, proposal);
    let next = fill.all;
    if (fill.conflicts.length > 0) {
      const labels = fill.conflicts.map(key => t(`skills.editor.${String(key)}`));
      if (!(await confirm(draftReplaceQuestion(t, labels)))) next = fill.onlyUntouched;
    }
    const nameAsOffered = !now.name.trim() || now.name === newForm.name;
    if (nameAsOffered && draft.name) next = { ...next, name: freeFileName(names, draft.name) };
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
        const now = await send<NativeSkillDetail>(MessageType.GET_NATIVE_SKILL, { name: detail.name });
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
   * A save that stays in this editor, or opens the saved skill's when its name is new here: in place
   * of this path for a first save or a rename, after it for a copy.
   */
  const saved = (answer: NativeSkillSaved, message: string, from: string | null, replace = true) => {
    skills.apply(answer.skills);
    dropSkillDraft(from ?? NEW_SKILL_KEY);
    setRestored(false);
    if (from === answer.skill.name) {
      show(answer.skill);
      setNote(message);
      return;
    }
    keepNothing.current = true;
    handOverSkill(answer.skill, message);
    onOpen(answer.skill.name, { replace });
  };

  const save = async () => {
    if (detail === null) {
      await run(async () => {
        const answer = await send<NativeSkillSaved>(MessageType.CREATE_NATIVE_SKILL, { name: form.name.trim(), ...skillFieldsOf(form) });
        saved(answer, t('skills.editor.created'), null);
      });
      return;
    }
    const base = detail.sha256;
    if (!base) return;
    const to = form.name.trim();
    const renaming = !textMode && to !== detail.name;
    if (renaming && !(await confirm(skillRenameQuestion(t, detail.name, to)))) return;
    await run(async () => {
      const answer = await send<NativeSkillSaved>(MessageType.UPDATE_NATIVE_SKILL, {
        name: detail.name,
        baseDigest: base,
        ...(renaming ? { newName: to } : {}),
        ...(textMode ? { raw } : skillFieldsOf(form)),
      });
      saved(answer, t('skills.editor.saved'), detail.name);
    }, base);
  };

  const reload = async () => {
    if (!detail) return;
    await run(async () => {
      show(await send<NativeSkillDetail>(MessageType.GET_NATIVE_SKILL, { name: detail.name }));
      setRestored(false);
    });
  };

  const discard = () => {
    // The saved state, in the mode the user is in: the text stays the text.
    if (detail) show(detail, textMode && detail.text !== null ? { form: skillFormOf(detail), raw: detail.text } : null);
    else setForm(initial);
    setRestored(false);
    setError('');
  };

  /** The app's skill becomes the user's own folder under the same name, which then replaces it. */
  const customize = async () => {
    if (!detail) return;
    const content = detail.text !== null ? { raw: detail.text } : skillFieldsOf(skillFormOf(detail));
    await run(async () => {
      const answer = await send<NativeSkillSaved>(MessageType.CREATE_NATIVE_SKILL, { name: detail.name, ...content });
      saved(answer, t('skills.editor.customized'), detail.name);
    });
  };

  /** A copy under a free name with its text files, saved at once, then its editor. Unsaved changes here are asked about first. */
  const duplicate = async () => {
    if (!detail) return;
    if ((dirty || fileDirty) && !(await askLeave())) return;
    await run(async () => {
      const copy = await duplicateSkill(send, detail, names, t('skills.copyUnavailable'));
      const message = copy.left.length > 0
        ? `${t('skills.editor.copied', { name: detail.name })} ${t('skills.editor.copyLeft', { count: copy.left.length, files: copy.left.join(', ') })}`
        : t('skills.editor.copied', { name: detail.name });
      saved(copy.saved, message, detail.name, false);
    });
  };

  const remove = async () => {
    if (!detail) return;
    if (!(await confirm(skillDeleteQuestion(t, detail)))) return;
    const base = detail.sha256;
    await run(async () => {
      const answer = await send<NativeSkillDeleted>(MessageType.DELETE_NATIVE_SKILL, { name: detail.name, ...(base ? { baseDigest: base } : {}) });
      skills.apply(answer.skills);
      dropSkillDraft(detail.name);
      if (answer.restored) {
        // The app's or the plugin's skill is back under this name.
        try {
          show(await send<NativeSkillDetail>(MessageType.GET_NATIVE_SKILL, { name: detail.name }));
          setRestored(false);
          setNote(t('skills.editor.restored'));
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

  const openPath = (type: MessageType, payload: Record<string, unknown>) => {
    send(type, payload).catch((caught: unknown) => setError(messageOf(caught)));
  };

  /** A file change keeps the form as it is: only the list of files is taken from the answer. */
  const filesChanged = useCallback((next: NativeSkillDetail) => {
    setDetail(current => (current
      ? { ...current, files: next.files, filesTruncated: next.filesTruncated, linksSkipped: next.linksSkipped }
      : current));
  }, []);

  const backButton = (
    <button type="button" onClick={() => { void back(); }} className={`${quietButton} inline-flex items-center gap-1.5`}>
      <ArrowLeftIcon aria-hidden="true" className="h-4 w-4 rtl:-scale-x-100" />
      {t('skills.editor.back')}
    </button>
  );

  if (name !== null && !detail) {
    return (
      <div data-skill-editor={name} className="space-y-3">
        {backButton}
        {loadError
          ? <p role="status" data-skill-load-error className="m-0 text-sm text-state-error-fg">{loadError}</p>
          : <p role="status" className="m-0 text-sm text-text-secondary">{t('skills.editor.loading')}</p>}
      </div>
    );
  }

  const source = detail ? detail.source : 'user';
  const sourceLine = detail === null
    ? t('skills.editor.notSaved')
    : source === 'plugin' ? t('skills.source.plugin', { plugin: detail.plugin ?? '' }) : t(`skills.source.${source}`);
  const broken = Boolean(detail?.problem);
  const unreadable = broken && detail?.text === null;
  const limits = detail?.limits ?? DEFAULT_SKILL_LIMITS;
  const bad = badNameChars(form.name);
  const sameName = (other: string) => other.toLowerCase() === form.name.trim().toLowerCase();
  const nameOwner = form.name.trim() && form.name.trim() !== detail?.name ? listed.find(skill => sameName(skill.name)) : undefined;
  const takenByYours = nameOwner && skillSource(nameOwner) === 'user';
  const replacing = nameOwner && !takenByYours ? nameOwner : undefined;
  const descriptionLength = [...form.description].length;
  const hintLength = [...form.argumentHint].length;
  const hintBad = hasControlChars(form.argumentHint) || hintLength > MAX_ARGUMENT_HINT;
  const bytes = textMode
    ? utf8Bytes(raw ?? '')
    : skillFileBytes(form, detail ? { text: detail.text, instructions: detail.instructions, form: initial } : null);
  const neither = !form.modelInvocable && !form.userInvocable;
  const describe = (...parts: Array<string | false | undefined>) => parts.filter(Boolean).join(' ') || undefined;
  const shownName = detail ? (detail.userInvocable ? `/${detail.name}` : detail.name) : '';

  let tryBlock: TryBlock = startBlock;
  if (!tryBlock) {
    if (detail === null) tryBlock = 'unsaved';
    else if (dirty) tryBlock = 'changed';
    else if (!detail.userInvocable || broken) tryBlock = 'noCommand';
    else if (!detail.enabled) tryBlock = 'off';
  }

  return (
    <div data-skill-editor={detail?.name ?? ''} className="space-y-5">
      {backButton}
      <div className="space-y-1.5">
        <div className="flex flex-wrap items-start gap-3">
          <div className="min-w-0 flex-1 basis-48">
            <h2 title={detail?.name} className="m-0 truncate text-start text-[1.0769rem] font-semibold text-text-primary">
              {detail ? <span dir="ltr" className="font-mono">{shownName}</span> : t('skills.editor.newTitle')}
            </h2>
            <p className="m-0 mt-0.5 text-xs text-text-tertiary">
              {sourceLine}
              {detail && !detail.enabled && !broken && ` · ${t('skills.editor.off')}`}
            </p>
          </div>
          <button
            type="button"
            disabled={tryBlock !== null || saving}
            aria-describedby={tryBlock ? `${ids}-try-reason` : `${ids}-try-hint`}
            onClick={() => { if (detail) startChat(detail.name); }}
            className={quietButton}
          >
            {t('skills.editor.try')}
          </button>
        </div>
        {tryBlock
          ? (
            <p id={`${ids}-try-reason`} data-try-reason className="m-0 text-xs text-text-secondary">
              {t(`skills.editor.tryBlock.${tryBlock}`, { name: detail?.name ?? '' })}
            </p>
          )
          : <p id={`${ids}-try-hint`} className="m-0 text-xs text-text-secondary">{t('skills.editor.tryHint', { name: detail?.name ?? '' })}</p>}
      </div>

      {restored && (
        <div data-skill-restored-draft role="status" className="flex flex-wrap items-center gap-2 rounded-[10px] border border-border-subtle bg-surface-raised p-3">
          <p className="m-0 min-w-0 flex-1 basis-48 text-sm text-text-primary">{t('skills.editor.draftBack')}</p>
          <button type="button" onClick={discard} className={quietButton}>{t('skills.editor.discard')}</button>
        </div>
      )}

      {detail && source === 'app' && (
        <div data-skill-source="app" className="space-y-2 rounded-[10px] border border-border-subtle bg-surface-raised p-3">
          <p className="m-0 text-sm text-text-primary">{t('skills.editor.appNote')}</p>
          <button type="button" disabled={saving} onClick={() => { void customize(); }} className={primaryButton}>{t('skills.editor.customize')}</button>
        </div>
      )}
      {detail && source === 'plugin' && (
        <div data-skill-source="plugin" className="space-y-2 rounded-[10px] border border-border-subtle bg-surface-raised p-3">
          <p className="m-0 text-sm text-text-primary">{t('skills.editor.pluginNote', { plugin: detail.plugin ?? '' })}</p>
          <button type="button" disabled={saving} onClick={() => { void duplicate(); }} className={primaryButton}>{t('skills.editor.duplicateOwn')}</button>
        </div>
      )}
      {detail && source === 'user' && detail.replaces && (
        <div data-skill-replaces={detail.replaces.source} className="flex flex-wrap items-center gap-2 rounded-[10px] border border-border-subtle bg-surface-raised p-3">
          <p className="m-0 min-w-0 flex-1 basis-48 text-sm text-text-primary">
            {detail.replaces.source === 'app'
              ? t('skills.editor.replacesApp')
              : t('skills.editor.replacesPlugin', { plugin: detail.replaces.plugin })}
          </p>
          {detail.replaces.source === 'app' && (
            <button type="button" disabled={saving} onClick={() => { void remove(); }} className={quietButton}>{t('skills.editor.restore')}</button>
          )}
        </div>
      )}
      {detail?.problem && (
        // Two lines: some reasons are whole sentences of their own.
        <div data-skill-problem role="status" className="space-y-0.5 text-sm text-state-warning-fg">
          <p className="m-0 font-medium">{t('skills.editor.problem')}</p>
          <p className="m-0">{t(`skills.problem.${detail.problem}`)}</p>
        </div>
      )}

      {detail === null && (
        <DraftBox<NativeSkillDraft> type={MessageType.WRITE_NATIVE_SKILL_DRAFT} send={send} onDrafted={fillDraft} disabled={saving} />
      )}

      {unreadable ? null : textMode ? (
        <div className="space-y-1">
          <label className={fieldLabel} htmlFor={`${ids}-raw`}>{t('skills.editor.raw')}</label>
          <textarea
            id={`${ids}-raw`}
            dir="ltr"
            rows={18}
            value={raw ?? ''}
            spellCheck={false}
            aria-describedby={describe(`${ids}-raw-hint`, fieldErrors.raw && `${ids}-raw-error`)}
            onChange={(event) => { setRaw(event.target.value); setNote(''); }}
            className={`${field} resize-y font-mono text-[0.8846rem]`}
          />
          <div className="flex flex-wrap justify-between gap-2">
            <p id={`${ids}-raw-hint`} className={fieldHint}>{t('skills.editor.rawHint')}</p>
            <p className={`${fieldHint} ${bytes > limits.skillBytes ? 'text-state-warning-fg' : ''}`}>{t('skills.editor.size', { used: kib(bytes), max: kib(limits.skillBytes) })}</p>
          </div>
          {fieldErrors.raw && <p id={`${ids}-raw-error`} role="status" data-field-error="raw" className={fieldError}>{fieldErrors.raw}</p>}
        </div>
      ) : (
        <div className="space-y-4">
          <div>
            <label className={fieldLabel} htmlFor={`${ids}-name`}>{t('skills.editor.name')}</label>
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
                ? t('skills.editor.nameBad', { chars: bad.map(char => (char.trim() ? char : '␣')).join(' ') })
                : takenByYours
                  ? t('skills.editor.nameTaken')
                  : replacing
                    ? skillSource(replacing) === 'app'
                      ? t('skills.editor.nameReplacesApp')
                      : t('skills.editor.nameReplacesPlugin', { plugin: replacing.plugin ?? '' })
                    : t('skills.editor.nameHint')}
            </p>
            {fieldErrors.name && <p id={`${ids}-name-error`} role="status" data-field-error="name" className={fieldError}>{fieldErrors.name}</p>}
          </div>

          <div>
            <label className={fieldLabel} htmlFor={`${ids}-description`}>{t('skills.editor.description')}</label>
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
              <p id={`${ids}-description-hint`} className={fieldHint}>{t('skills.editor.descriptionHint')}</p>
              <p className={`${fieldHint} ${descriptionLength > MAX_SKILL_DESCRIPTION ? 'text-state-warning-fg' : ''}`}>
                {t('skills.editor.counter', { used: descriptionLength, max: MAX_SKILL_DESCRIPTION })}
              </p>
            </div>
            {fieldErrors.description && <p id={`${ids}-description-error`} role="status" data-field-error="description" className={fieldError}>{fieldErrors.description}</p>}
          </div>

          <div>
            <label className={fieldLabel} htmlFor={`${ids}-instructions`}>{t('skills.editor.instructions')}</label>
            <textarea
              id={`${ids}-instructions`}
              rows={12}
              value={form.instructions}
              readOnly={!editable}
              aria-describedby={describe(`${ids}-instructions-hint`, form.userInvocable && `${ids}-arguments-hint`, fieldErrors.instructions && `${ids}-instructions-error`)}
              onChange={(event) => update({ instructions: event.target.value })}
              className={`${field} mt-1 resize-y font-mono text-[0.8846rem]`}
            />
            <div className="flex flex-wrap justify-between gap-2">
              <p id={`${ids}-instructions-hint`} className={fieldHint}>{t('skills.editor.instructionsHint')}</p>
              <p className={`${fieldHint} ${bytes > limits.skillBytes ? 'text-state-warning-fg' : ''}`}>{t('skills.editor.size', { used: kib(bytes), max: kib(limits.skillBytes) })}</p>
            </div>
            {form.userInvocable && (
              <p id={`${ids}-arguments-hint`} data-arguments-hint className={fieldHint}>
                {t('skills.editor.argumentsHint', { name: form.name.trim() || NEW_SKILL_NAME, placeholder: ARGUMENTS })}
              </p>
            )}
            {fieldErrors.instructions && <p id={`${ids}-instructions-error`} role="status" data-field-error="instructions" className={fieldError}>{fieldErrors.instructions}</p>}
          </div>

          <fieldset data-skill-invocation className="m-0 space-y-1.5 border-0 p-0" aria-describedby={describe(neither && `${ids}-neither`, fieldErrors.invocation && `${ids}-invocation-error`)}>
            <legend className={fieldLabel}>{t('skills.editor.invocation')}</legend>
            <label className="flex items-start gap-2 text-sm text-text-primary">
              <input
                type="checkbox"
                className="mt-0.5"
                checked={form.modelInvocable}
                disabled={!editable}
                aria-describedby={`${ids}-model-hint`}
                onChange={(event) => update({ modelInvocable: event.target.checked })}
              />
              <span>{t('skills.editor.modelInvocable')}</span>
            </label>
            <p id={`${ids}-model-hint`} className={`${fieldHint} ps-6`}>{t('skills.editor.modelInvocableHint')}</p>
            <label className="flex items-start gap-2 text-sm text-text-primary">
              <input
                type="checkbox"
                className="mt-0.5"
                checked={form.userInvocable}
                disabled={!editable}
                aria-describedby={`${ids}-user-hint`}
                onChange={(event) => update({ userInvocable: event.target.checked })}
              />
              <span>{t('skills.editor.userInvocable')}</span>
            </label>
            <p id={`${ids}-user-hint`} className={`${fieldHint} ps-6`}>
              {t('skills.editor.userInvocableHint', { name: form.name.trim() || NEW_SKILL_NAME })}
            </p>
            {neither && !fieldErrors.invocation && (
              <p id={`${ids}-neither`} className="m-0 text-xs text-state-warning-fg">{t('skills.editor.neither')}</p>
            )}
            {fieldErrors.invocation && <p id={`${ids}-invocation-error`} role="status" data-field-error="invocation" className={fieldError}>{fieldErrors.invocation}</p>}
          </fieldset>

          <div>
            <label className={fieldLabel} htmlFor={`${ids}-hint`}>{t('skills.editor.argumentHint')}</label>
            <input
              id={`${ids}-hint`}
              value={form.argumentHint}
              readOnly={!editable}
              placeholder="<version>"
              autoComplete="off"
              aria-invalid={hintBad || Boolean(fieldErrors.argumentHint)}
              aria-describedby={describe(`${ids}-hint-hint`, fieldErrors.argumentHint && `${ids}-hint-error`)}
              onChange={(event) => update({ argumentHint: event.target.value })}
              className={`${field} mt-1`}
            />
            <div className="flex flex-wrap justify-between gap-2">
              <p id={`${ids}-hint-hint`} className={`${fieldHint} ${hasControlChars(form.argumentHint) ? 'text-state-warning-fg' : ''}`}>
                {hasControlChars(form.argumentHint) ? t('skills.editor.argumentHintBad') : t('skills.editor.argumentHintHint', { name: form.name.trim() || NEW_SKILL_NAME })}
              </p>
              <p className={`${fieldHint} ${hintLength > MAX_ARGUMENT_HINT ? 'text-state-warning-fg' : ''}`}>
                {t('skills.editor.counter', { used: hintLength, max: MAX_ARGUMENT_HINT })}
              </p>
            </div>
            {fieldErrors.argumentHint && <p id={`${ids}-hint-error`} role="status" data-field-error="argumentHint" className={fieldError}>{fieldErrors.argumentHint}</p>}
          </div>

          <AllowedToolsField
            value={form.allowedTools}
            onChange={(allowedTools) => update({ allowedTools })}
            disabled={!editable}
            error={fieldErrors.allowedTools}
          />
        </div>
      )}

      <SkillFiles detail={detail} send={send} onChange={filesChanged} onDirtyChange={setFileDirty} />

      {!unreadable && <SkillPreview form={form} files={detail?.files ?? []} />}

      <details data-skill-file className="rounded-[10px] border border-border-subtle p-2.5">
        <summary className="cursor-pointer text-sm font-medium text-text-primary">{t('skills.editor.file')}</summary>
        <div className="mt-2 space-y-2">
          {detail?.path && (
            <div className="space-y-1.5">
              <p dir="ltr" className="m-0 break-all text-start font-mono text-xs text-text-secondary">{detail.path}</p>
              <div className="flex flex-wrap gap-2">
                <button type="button" onClick={() => openPath(MessageType.OPEN_FILE, { filePath: skillFilePath(detail.path ?? '') })} className={quietButton}>{t('skills.editor.openFile')}</button>
                <button type="button" onClick={() => openPath(MessageType.REVEAL_PATH, { path: detail.path })} className={quietButton}>{t('skills.editor.reveal')}</button>
              </div>
            </div>
          )}
          {detail === null
            ? <p className="m-0 text-xs text-text-secondary">{t('skills.editor.fileNew')}</p>
            : (
              <>
                {dirty && <p className="m-0 text-xs text-text-secondary">{t('skills.editor.fileUnsaved')}</p>}
                {detail.text !== null
                  ? <pre data-skill-file-text dir="ltr" className="m-0 max-h-80 overflow-auto whitespace-pre-wrap break-words rounded-md bg-surface-sunken p-2 text-start font-mono text-xs text-text-primary">{detail.text}</pre>
                  : <p className="m-0 text-xs text-text-secondary">{t('skills.editor.fileUnavailable')}</p>}
              </>
            )}
        </div>
      </details>

      {stale && (
        <div data-skill-stale role="status" className="flex flex-wrap items-center gap-2 rounded-[10px] border border-state-warning-border bg-state-warning-bg p-3">
          <p className="m-0 min-w-0 flex-1 basis-48 text-sm text-text-primary">{t('skills.editor.stale')}</p>
          <button type="button" disabled={saving} onClick={() => { void reload(); }} className={quietButton}>{t('skills.editor.reload')}</button>
        </div>
      )}
      {error && <p role="status" data-skill-error className="m-0 text-sm text-state-error-fg">{error}</p>}
      {note && <p role="status" data-skill-note className="m-0 text-sm text-state-success-fg">{note}</p>}

      <div className="flex flex-wrap items-center gap-2 border-t border-border-subtle pt-3">
        {editable && !unreadable && (
          <button type="button" disabled={saving || (detail !== null && !dirty)} onClick={() => { void save(); }} className={primaryButton}>
            {saving ? t('skills.editor.saving') : detail === null ? t('skills.editor.create') : t('skills.editor.save')}
          </button>
        )}
        {editable && dirty && (
          <button type="button" disabled={saving} onClick={discard} className={quietButton}>{t('skills.editor.discard')}</button>
        )}
        {detail && editable && !broken && detail.text !== null && (
          textMode
            ? <button type="button" disabled={saving || dirty} title={dirty ? t('skills.editor.toFormBlocked') : undefined} onClick={() => setRaw(null)} className={quietButton}>{t('skills.editor.toForm')}</button>
            : <button type="button" disabled={saving || dirty} title={dirty ? t('skills.editor.toTextBlocked') : undefined} onClick={() => setRaw(detail.text)} className={quietButton}>{t('skills.editor.toText')}</button>
        )}
        {detail && editable && !broken && (
          <button type="button" disabled={saving} onClick={() => { void duplicate(); }} className={quietButton}>{t('skills.editor.duplicate')}</button>
        )}
        {detail && editable && detail.replaces?.source !== 'app' && (
          <button type="button" disabled={saving} onClick={() => { void remove(); }} className={dangerButton}>{t('skills.editor.delete')}</button>
        )}
      </div>
      {confirmDialog}
    </div>
  );
}
