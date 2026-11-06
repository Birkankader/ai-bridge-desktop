import { useEffect, useId, useState } from 'react';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { useTranslation } from '@/i18n';
import {
  MessageType,
  parseFieldError,
  type NativeSkillAddSkip,
  type NativeSkillDetail,
  type NativeSkillFile,
  type NativeSkillFileContent,
  type NativeSkillFileSaved,
  type NativeSkillFilesAdded,
} from '@/shared';
import { kib, utf8Bytes } from '../fileNames';
import { field, fieldError, fieldHint, fieldLabel, primaryButton, quietButton } from '../styles';
import { skillFileCloseQuestion, skillFileDeleteQuestion } from './skillQuestions';
import { BUNDLE_FOLDERS, DEFAULT_SKILL_LIMITS, baseName, fileTree, sizeOf, type BundleFolder, type FileFolder } from './skillRules';
import type { Skills } from './useSkills';

const messageOf = (caught: unknown) => (caught instanceof Error ? caught.message : String(caught));
const smallButton = 'rounded-md border border-border-default px-2 py-0.5 text-xs text-text-primary hover:bg-surface-hover disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus';
const smallDanger = 'rounded-md border border-state-error-border px-2 py-0.5 text-xs text-state-error-fg hover:bg-state-error-bg disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus';

interface OpenFile {
  path: string;
  /** The digest of the bytes the text was read from: a save sends it back. */
  base: string;
  /** The text as it is saved. */
  saved: string;
  text: string;
}

interface Props {
  /** The saved skill; null while it is not saved yet. */
  detail: NativeSkillDetail | null;
  send: Skills['send'];
  /** A change of files answered with the skill: the editor takes its list of files from it. */
  onChange: (next: NativeSkillDetail) => void;
  /** Whether an open file has unsaved text, so leaving the editor asks. */
  onDirtyChange: (dirty: boolean) => void;
}

/**
 * A skill's own files: the tree of `references/` and `scripts/`, a new file, a text file opened and
 * saved in place, a rename or a move, a delete, and files added from disk. A file that is not text
 * or is over the limit is listed with its size and can be moved or deleted, never opened. The app
 * never runs a script: the agent can only read these files.
 */
export function SkillFiles({ detail, send, onChange, onDirtyChange }: Props) {
  const { t } = useTranslation('teams');
  const ids = useId();
  const { confirm, confirmDialog } = useConfirmDialog();
  const limits = detail?.limits ?? DEFAULT_SKILL_LIMITS;
  const editable = detail?.editable ?? false;
  const [folder, setFolder] = useState<BundleFolder>('references');
  const [creating, setCreating] = useState<string | null>(null);
  const [createError, setCreateError] = useState('');
  const [opened, setOpened] = useState<OpenFile | null>(null);
  const [fileFieldError, setFileFieldError] = useState('');
  const [fileError, setFileError] = useState('');
  const [fileStale, setFileStale] = useState(false);
  const [fileNote, setFileNote] = useState('');
  const [moving, setMoving] = useState<{ path: string; to: string } | null>(null);
  const [moveError, setMoveError] = useState('');
  const [added, setAdded] = useState<{ added: string[]; skipped: Array<{ name: string; reason: NativeSkillAddSkip }> } | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  const dirty = opened !== null && opened.text !== opened.saved;
  useEffect(() => { onDirtyChange(dirty); }, [dirty, onDirtyChange]);
  useEffect(() => () => onDirtyChange(false), [onDirtyChange]);

  /** One file action at a time; [fail] shows what it refused. */
  const act = async (task: () => Promise<void>, fail: (message: string, field: string | null) => void | Promise<void>) => {
    setBusy(true);
    setError('');
    try {
      await task();
    } catch (caught) {
      const { field: named, message } = parseFieldError(messageOf(caught));
      await fail(message, named);
    } finally {
      setBusy(false);
    }
  };

  /** Whether an open file with unsaved text may be put away. */
  const mayClose = async () => !dirty || !opened || confirm(skillFileCloseQuestion(t, opened.path));

  const showFile = (path: string, content: NativeSkillFileContent) => {
    setOpened({ path, base: content.sha256, saved: content.content, text: content.content });
    setFileFieldError('');
    setFileError('');
    setFileStale(false);
    setFileNote('');
  };

  const openFile = async (file: NativeSkillFile) => {
    if (!detail || !(await mayClose())) return;
    await act(async () => {
      showFile(file.path, await send<NativeSkillFileContent>(MessageType.GET_NATIVE_SKILL_FILE, { name: detail.name, path: file.path }));
    }, (message) => { setOpened(null); setError(message); });
  };

  const closeFile = async () => {
    if (await mayClose()) setOpened(null);
  };

  const saveFile = async () => {
    if (!detail || !opened) return;
    const { path, base, text } = opened;
    setFileFieldError('');
    setFileError('');
    setFileStale(false);
    setFileNote('');
    await act(async () => {
      const answer = await send<NativeSkillFileSaved>(MessageType.UPDATE_NATIVE_SKILL_FILE, { name: detail.name, path, content: text, baseDigest: base });
      onChange(answer.skill);
      setOpened(current => (current && current.path === path ? { ...current, base: answer.file.sha256 ?? base, saved: text } : current));
      setFileNote(t('skills.ownFiles.saved'));
    }, async (message, named) => {
      if (named) {
        setFileFieldError(message);
        return;
      }
      // Changed since it was opened: offered again rather than written over.
      try {
        const now = await send<NativeSkillFileContent>(MessageType.GET_NATIVE_SKILL_FILE, { name: detail.name, path });
        if (now.sha256 !== base) {
          setFileStale(true);
          return;
        }
      } catch {
        // Gone or unreadable: the core's sentence says what happened.
      }
      setFileError(message);
    });
  };

  const reloadFile = async () => {
    if (!detail || !opened) return;
    const { path } = opened;
    await act(async () => {
      showFile(path, await send<NativeSkillFileContent>(MessageType.GET_NATIVE_SKILL_FILE, { name: detail.name, path }));
    }, (message) => setFileError(message));
  };

  /** The files as they are now, after a refusal that says the list is out of date. */
  const reloadList = async () => {
    if (!detail) return;
    await act(async () => {
      onChange(await send<NativeSkillDetail>(MessageType.GET_NATIVE_SKILL, { name: detail.name }));
    }, (message) => setError(message));
  };

  const createFile = async () => {
    if (!detail || creating === null) return;
    const name = creating.trim().replace(/^\/+/, '');
    if (!name) return;
    if (!(await mayClose())) return;
    const path = `${folder}/${name}`;
    setCreateError('');
    await act(async () => {
      const answer = await send<NativeSkillFileSaved>(MessageType.UPDATE_NATIVE_SKILL_FILE, { name: detail.name, path, content: '' });
      onChange(answer.skill);
      setCreating(null);
      setOpened({ path: answer.file.path, base: answer.file.sha256 ?? '', saved: '', text: '' });
      setFileFieldError('');
      setFileError('');
      setFileStale(false);
      setFileNote(t('skills.ownFiles.created'));
    }, (message) => setCreateError(message));
  };

  const moveFile = async (file: NativeSkillFile) => {
    if (!detail || !moving) return;
    const to = moving.to.trim();
    if (!to || to === file.path) {
      setMoving(null);
      return;
    }
    if (opened?.path === file.path && dirty) {
      setMoveError(t('skills.ownFiles.moveUnsaved'));
      return;
    }
    setMoveError('');
    await act(async () => {
      const answer = await send<NativeSkillFileSaved>(MessageType.UPDATE_NATIVE_SKILL_FILE, {
        name: detail.name,
        path: file.path,
        newPath: to,
        ...(file.sha256 ? { baseDigest: file.sha256 } : {}),
      });
      onChange(answer.skill);
      setMoving(null);
      setOpened(current => (current && current.path === file.path
        ? { ...current, path: answer.file.path, base: answer.file.sha256 ?? current.base }
        : current));
    }, (message, named) => {
      if (named) setMoveError(message);
      else setError(message);
    });
  };

  const deleteFile = async (file: NativeSkillFile) => {
    if (!detail || !(await confirm(skillFileDeleteQuestion(t, file.path)))) return;
    await act(async () => {
      const answer = await send<{ skill: NativeSkillDetail }>(MessageType.DELETE_NATIVE_SKILL_FILE, {
        name: detail.name,
        path: file.path,
        ...(file.sha256 ? { baseDigest: file.sha256 } : {}),
      });
      onChange(answer.skill);
      setOpened(current => (current?.path === file.path ? null : current));
    }, (message) => setError(message));
  };

  const addFiles = async () => {
    if (!detail) return;
    setAdded(null);
    await act(async () => {
      const answer = await send<NativeSkillFilesAdded>(MessageType.ADD_NATIVE_SKILL_FILES, { name: detail.name, folder }, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
      if (answer.status !== 'ok') return;
      onChange(answer.skill);
      setAdded({ added: answer.added, skipped: answer.skipped });
    }, (message) => setError(message));
  };

  const fileRow = (file: NativeSkillFile) => {
    const openable = file.text && !file.tooLarge;
    const isMoving = moving?.path === file.path;
    return (
      <li key={file.path} data-skill-file-row={file.path} className="min-w-0 space-y-1 py-0.5">
        <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
          <span dir="ltr" title={file.path} className="min-w-0 truncate font-mono text-[0.8846rem] text-text-primary">{baseName(file.path)}</span>
          <span className="shrink-0 text-xs text-text-tertiary">{t('skills.ownFiles.size', { size: sizeOf(file.bytes) })}</span>
          {file.tooLarge
            ? <span className="shrink-0 text-xs text-state-warning-fg">{t('skills.ownFiles.tooLarge', { max: kib(limits.fileBytes) })}</span>
            : !file.text && <span className="shrink-0 text-xs text-text-tertiary">{t('skills.ownFiles.notText')}</span>}
          <span className="ms-auto flex shrink-0 flex-wrap gap-1">
            {openable && (
              <button type="button" disabled={busy} onClick={() => { void openFile(file); }} aria-label={t('skills.ownFiles.openNamed', { path: file.path })} className={smallButton}>
                {t('skills.ownFiles.open')}
              </button>
            )}
            {editable && (
              <>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => { setMoving(isMoving ? null : { path: file.path, to: file.path }); setMoveError(''); }}
                  aria-expanded={isMoving}
                  aria-label={t('skills.ownFiles.moveNamed', { path: file.path })}
                  className={smallButton}
                >
                  {t('skills.ownFiles.move')}
                </button>
                <button type="button" disabled={busy} onClick={() => { void deleteFile(file); }} aria-label={t('skills.ownFiles.deleteNamed', { path: file.path })} className={smallDanger}>
                  {t('skills.ownFiles.delete.button')}
                </button>
              </>
            )}
          </span>
        </div>
        {isMoving && (
          <div className="space-y-1 rounded-md border border-border-subtle p-2">
            <label htmlFor={`${ids}-move`} className={fieldLabel}>{t('skills.ownFiles.moveTo')}</label>
            <div className="flex flex-wrap items-center gap-2">
              <input
                id={`${ids}-move`}
                dir="ltr"
                value={moving.to}
                spellCheck={false}
                autoComplete="off"
                aria-describedby={`${ids}-move-hint${moveError ? ` ${ids}-move-error` : ''}`}
                onChange={(event) => { setMoving({ path: file.path, to: event.target.value }); setMoveError(''); }}
                onKeyDown={(event) => {
                  if (event.key === 'Enter') { event.preventDefault(); void moveFile(file); }
                  if (event.key === 'Escape') { event.preventDefault(); setMoving(null); }
                }}
                className={`${field} min-w-0 flex-1 basis-48 font-mono text-[0.8846rem]`}
              />
              <button type="button" disabled={busy || !moving.to.trim()} onClick={() => { void moveFile(file); }} className={quietButton}>{t('skills.ownFiles.moveSave')}</button>
              <button type="button" onClick={() => setMoving(null)} className={quietButton}>{t('skills.ownFiles.cancel')}</button>
            </div>
            <p id={`${ids}-move-hint`} className={fieldHint}>{t('skills.ownFiles.pathHint', { depth: limits.depth })}</p>
            {moveError && <p id={`${ids}-move-error`} role="status" data-field-error="path" className={fieldError}>{moveError}</p>}
          </div>
        )}
      </li>
    );
  };

  const folderItem = (item: FileFolder) => (
    <li key={item.path} className="min-w-0">
      <span dir="ltr" className="block text-start font-mono text-[0.8846rem] font-medium text-text-secondary">{item.name}/</span>
      <ul className="m-0 list-none space-y-0.5 border-s border-border-subtle ps-3">
        {item.folders.map(folderItem)}
        {item.files.map(fileRow)}
      </ul>
    </li>
  );

  const tree = detail ? fileTree(detail.files) : [];
  const fileBytes = opened ? utf8Bytes(opened.text) : 0;

  return (
    <section data-skill-files aria-labelledby={`${ids}-title`} className="space-y-3 rounded-[10px] border border-border-subtle p-3">
      <h3 id={`${ids}-title`} className="m-0 text-sm font-medium text-text-primary">{t('skills.ownFiles.title')}</h3>
      <p className="m-0 text-xs text-text-secondary">
        {t('skills.ownFiles.limits', { files: limits.files, depth: limits.depth, size: kib(limits.fileBytes) })}
      </p>
      <p data-skill-scripts-note className="m-0 text-xs text-text-secondary">{t('skills.ownFiles.scriptsNote')}</p>

      {detail === null ? (
        <p data-skill-files-unsaved className="m-0 text-sm text-text-secondary">{t('skills.ownFiles.saveFirst')}</p>
      ) : (
        <>
          {editable && (
            <div className="flex flex-wrap items-end gap-2">
              <div>
                <label htmlFor={`${ids}-folder`} className={fieldLabel}>{t('skills.ownFiles.folder')}</label>
                <select
                  id={`${ids}-folder`}
                  dir="ltr"
                  value={folder}
                  onChange={(event) => setFolder(event.target.value as BundleFolder)}
                  className={`${field} mt-1 w-auto font-mono text-[0.8846rem]`}
                >
                  {BUNDLE_FOLDERS.map(root => <option key={root} value={root}>{root}/</option>)}
                </select>
              </div>
              <button type="button" disabled={busy} onClick={() => { setCreating(creating === null ? '' : null); setCreateError(''); }} aria-expanded={creating !== null} className={quietButton}>
                {t('skills.ownFiles.new')}
              </button>
              <button type="button" disabled={busy} onClick={() => { void addFiles(); }} className={quietButton}>{t('skills.ownFiles.add')}</button>
            </div>
          )}

          {creating !== null && (
            <div data-skill-new-file className="space-y-1 rounded-md border border-border-subtle p-2">
              <label htmlFor={`${ids}-new`} className={fieldLabel}>{t('skills.ownFiles.newName', { folder: `${folder}/` })}</label>
              <div className="flex flex-wrap items-center gap-2">
                <input
                  id={`${ids}-new`}
                  dir="ltr"
                  value={creating}
                  placeholder="notes.md"
                  spellCheck={false}
                  autoComplete="off"
                  aria-describedby={`${ids}-new-hint${createError ? ` ${ids}-new-error` : ''}`}
                  onChange={(event) => { setCreating(event.target.value); setCreateError(''); }}
                  onKeyDown={(event) => {
                    if (event.key === 'Enter') { event.preventDefault(); void createFile(); }
                    if (event.key === 'Escape') { event.preventDefault(); setCreating(null); }
                  }}
                  className={`${field} min-w-0 flex-1 basis-48 font-mono text-[0.8846rem]`}
                />
                <button type="button" disabled={busy || !creating.trim()} onClick={() => { void createFile(); }} className={quietButton}>{t('skills.ownFiles.create')}</button>
                <button type="button" onClick={() => setCreating(null)} className={quietButton}>{t('skills.ownFiles.cancel')}</button>
              </div>
              <p id={`${ids}-new-hint`} className={fieldHint}>{t('skills.ownFiles.nameHint', { depth: limits.depth })}</p>
              {createError && <p id={`${ids}-new-error`} role="status" data-field-error="path" className={fieldError}>{createError}</p>}
            </div>
          )}

          {added && (
            <div data-skill-added role="status" className="space-y-1 rounded-md border border-border-subtle bg-surface-raised p-2">
              <p className="m-0 text-sm text-text-primary">{t('skills.ownFiles.added', { count: added.added.length })}</p>
              {added.skipped.length > 0 && (
                <>
                  <p className="m-0 text-sm text-state-warning-fg">{t('skills.ownFiles.skipped', { count: added.skipped.length })}</p>
                  <ul className="m-0 list-disc space-y-0.5 ps-5 text-xs text-text-secondary">
                    {added.skipped.map(item => (
                      <li key={item.name}>
                        <span dir="ltr" className="font-mono">{item.name}</span>{': '}{t(`skills.ownFiles.skip.${item.reason}`, { max: kib(limits.fileBytes), files: limits.files })}
                      </li>
                    ))}
                  </ul>
                </>
              )}
            </div>
          )}

          {tree.length === 0
            ? <p className="m-0 text-sm text-text-secondary">{t('skills.ownFiles.none')}</p>
            : <ul data-skill-file-tree aria-label={t('skills.ownFiles.title')} className="m-0 list-none space-y-1 p-0">{tree.map(folderItem)}</ul>}
          {detail.filesTruncated && <p className="m-0 text-xs text-state-warning-fg">{t('skills.ownFiles.truncated', { files: limits.files })}</p>}
          {Boolean(detail.linksSkipped) && <p className="m-0 text-xs text-text-secondary">{t('skills.ownFiles.links', { count: detail.linksSkipped })}</p>}
          {error && (
            <div role="status" data-skill-files-error className="flex flex-wrap items-center gap-2">
              <p className="m-0 min-w-0 flex-1 basis-48 text-sm text-state-error-fg">{error}</p>
              <button type="button" disabled={busy} onClick={() => { void reloadList(); }} className={quietButton}>{t('skills.ownFiles.reloadList')}</button>
            </div>
          )}

          {opened && (
            <div data-skill-file-editor={opened.path} className="space-y-2 rounded-md border border-border-default p-2.5">
              <div className="flex flex-wrap items-center gap-2">
                <h4 dir="ltr" title={opened.path} className="m-0 min-w-0 flex-1 truncate text-start font-mono text-[0.8846rem] font-medium text-text-primary">{opened.path}</h4>
                <button type="button" onClick={() => { void closeFile(); }} className={smallButton}>{t('skills.ownFiles.close.button')}</button>
              </div>
              <label htmlFor={`${ids}-text`} className="sr-only">{t('skills.ownFiles.textOf', { path: opened.path })}</label>
              <textarea
                id={`${ids}-text`}
                dir="ltr"
                rows={14}
                value={opened.text}
                readOnly={!editable}
                spellCheck={false}
                aria-describedby={`${ids}-size${fileFieldError ? ` ${ids}-text-error` : ''}`}
                onChange={(event) => {
                  const text = event.target.value;
                  setOpened(current => (current ? { ...current, text } : current));
                  setFileNote('');
                }}
                className={`${field} resize-y font-mono text-[0.8846rem]`}
              />
              <p id={`${ids}-size`} className={`${fieldHint} ${fileBytes > limits.fileBytes ? 'text-state-warning-fg' : ''}`}>
                {t('skills.editor.size', { used: kib(fileBytes), max: kib(limits.fileBytes) })}
              </p>
              {fileFieldError && <p id={`${ids}-text-error`} role="status" data-field-error="content" className={fieldError}>{fileFieldError}</p>}
              {fileStale && (
                <div data-skill-file-stale role="status" className="flex flex-wrap items-center gap-2 rounded-md border border-state-warning-border bg-state-warning-bg p-2">
                  <p className="m-0 min-w-0 flex-1 basis-48 text-sm text-text-primary">{t('skills.ownFiles.stale')}</p>
                  <button type="button" disabled={busy} onClick={() => { void reloadFile(); }} className={quietButton}>{t('skills.editor.reload')}</button>
                </div>
              )}
              {fileError && <p role="status" className="m-0 text-sm text-state-error-fg">{fileError}</p>}
              {fileNote && <p role="status" className="m-0 text-sm text-state-success-fg">{fileNote}</p>}
              {editable && (
                <div className="flex flex-wrap gap-2">
                  <button type="button" disabled={busy || !dirty} onClick={() => { void saveFile(); }} className={primaryButton}>{t('skills.ownFiles.save')}</button>
                  {dirty && (
                    <button type="button" disabled={busy} onClick={() => setOpened(current => (current ? { ...current, text: current.saved } : current))} className={quietButton}>
                      {t('skills.editor.discard')}
                    </button>
                  )}
                </div>
              )}
            </div>
          )}
        </>
      )}
      {confirmDialog}
    </section>
  );
}
