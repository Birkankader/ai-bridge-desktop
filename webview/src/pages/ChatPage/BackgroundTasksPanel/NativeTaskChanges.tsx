import { useEffect, useRef, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType, type NativeTask, type NativeTaskApplyPreview, type NativeTaskApplyResult, type NativeTaskChangedFile, type NativeTaskChangeFilePage, type NativeTaskChangesPage, type NativeTaskDetail, type NativeTaskFileVersion, type NativeTaskScope } from '@/shared';

const button = 'rounded border border-border-default px-3 py-1.5 text-xs hover:bg-surface-hover disabled:opacity-50';

function bytesFromBase64(value: string): Uint8Array {
  const decoded = atob(value);
  const bytes = new Uint8Array(decoded.length);
  for (let index = 0; index < decoded.length; index++) bytes[index] = decoded.charCodeAt(index);
  return bytes;
}

export function encodingLabel(encoding: NativeTaskFileVersion['encoding']): string {
  return ({ utf8: 'UTF-8', utf8_bom: 'UTF-8 BOM', utf16_le: 'UTF-16 LE', utf16_be: 'UTF-16 BE', binary: 'Binary' })[encoding];
}

/** Keeps a decoder alive across exact byte pages, including a split UTF-8 or UTF-16 code unit. */
export function createSavedTextDecoder(encoding: Exclude<NativeTaskFileVersion['encoding'], 'binary'>) {
  const decoder = new TextDecoder(encoding.startsWith('utf16') ? (encoding === 'utf16_le' ? 'utf-16le' : 'utf-16be') : 'utf-8', { fatal: true, ignoreBOM: false });
  return (dataBase64: string, final: boolean) => decoder.decode(bytesFromBase64(dataBase64), { stream: !final });
}

function Version({ version }: { version: NativeTaskFileVersion | null }) {
  const { t } = useTranslation('chat');
  if (!version) return <p className="text-xs text-text-secondary">{t('delegation.changeAbsent')}</p>;
  return <p className="break-all text-xs text-text-secondary">{encodingLabel(version.encoding)} · {version.bytes} {t('delegation.bytes')} · {version.mode} · SHA-256 {version.sha256}</p>;
}

function SavedFileSide({ file, side, scope }: { file: NativeTaskChangedFile; side: 'before' | 'after'; scope: NativeTaskScope }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const version = file[side];
  const [text, setText] = useState('');
  const [offset, setOffset] = useState<number | null>(version ? 0 : null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const request = useRef(0);
  const decoder = useRef<ReturnType<typeof createSavedTextDecoder> | null>(null);
  const next = async () => {
    if (!version || offset === null || busy) return;
    const token = ++request.current;
    setBusy(true); setError('');
    try {
      const page = await send<NativeTaskChangeFilePage>(MessageType.GET_NATIVE_TASK_CHANGE_FILE, { ...scope, fileId: file.fileId, side, offset });
      if (token !== request.current) return;
      if (page.fileId !== file.fileId || page.side !== side || page.offset !== offset || page.path !== file.path || page.totalBytes !== version.bytes || page.sha256 !== version.sha256 || page.encoding !== version.encoding) throw new Error(t('delegation.invalidChangePage'));
      const bytes = bytesFromBase64(page.dataBase64);
      if (bytes.length > 32768 || offset + bytes.length > page.totalBytes || (page.nextOffset !== null && (page.nextOffset !== offset + bytes.length || bytes.length === 0)) || (page.nextOffset === null && offset + bytes.length !== page.totalBytes)) throw new Error(t('delegation.invalidChangePage'));
      if (version.encoding !== 'binary') {
        decoder.current ??= createSavedTextDecoder(version.encoding);
        const decoded = decoder.current(page.dataBase64, page.nextOffset === null);
        setText(previous => previous + decoded);
      }
      setOffset(page.nextOffset);
    } catch (reason) { if (token === request.current) setError(String(reason)); }
    finally { if (token === request.current) setBusy(false); }
  };
  useEffect(() => () => { request.current++; }, []);
  return <div className="min-w-0 space-y-1 rounded border border-border-subtle p-2">
    <h5 className="text-xs font-semibold">{t(side === 'before' ? 'native.before' : 'native.after')}</h5>
    <Version version={version} />
    {version?.encoding === 'binary' && <p className="text-xs text-text-secondary">{t('delegation.binarySaved')}</p>}
    {version && version.encoding !== 'binary' && <>
      {text && <pre className="max-h-80 overflow-auto whitespace-pre-wrap break-words text-xs">{text}</pre>}
      {offset !== null && <button type="button" className={button} disabled={busy} onClick={() => { void next(); }}>{t(offset === 0 ? 'delegation.loadChangeFile' : 'delegation.moreChangeFile')}</button>}
      {offset !== null && offset > 0 && <p className="text-xs text-text-secondary">{t('delegation.textPreview', { bytes: offset, total: version.bytes, encoding: encodingLabel(version.encoding) })}</p>}
    </>}
    {error && <p role="alert" className="text-xs text-state-error-fg">{error}</p>}
  </div>;
}

function SavedFile({ file, scope }: { file: NativeTaskChangedFile; scope: NativeTaskScope }) {
  const { t } = useTranslation('chat');
  return <div className="space-y-2">
    <p className="break-all text-xs font-semibold">{file.path} · {t(`delegation.changeType.${file.change}`)}</p>
    <div className="grid min-w-0 grid-cols-1 gap-2 sm:grid-cols-2">
      <SavedFileSide key={`${file.fileId}:before`} file={file} side="before" scope={scope} />
      <SavedFileSide key={`${file.fileId}:after`} file={file} side="after" scope={scope} />
    </div>
  </div>;
}

export function NativeTaskChanges({ task, detail, scope }: { task: NativeTask; detail: NativeTaskDetail; scope: NativeTaskScope }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const workspace = detail.task.workspace ?? task.workspace;
  const changes = detail.task.result?.changes ?? task.result?.changes;
  const availability = detail.workspaceAvailability;
  const [files, setFiles] = useState<NativeTaskChangedFile[]>([]);
  const [offset, setOffset] = useState<number | null>(0);
  const [selected, setSelected] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [opening, setOpening] = useState<'worktree' | 'saved_changes' | null>(null);
  const [error, setError] = useState('');
  const [apply, setApply] = useState<NativeTaskApplyPreview | null>(null);
  const [applying, setApplying] = useState(false);
  const [applyNotice, setApplyNotice] = useState('');
  const request = useRef(0);
  const selectedFile = files.find(file => file.fileId === selected);
  useEffect(() => () => { request.current++; }, []);
  const load = async () => {
    if (!workspace || offset === null || loading) return;
    const token = ++request.current;
    setLoading(true); setError('');
    try {
      const page = await send<NativeTaskChangesPage>(MessageType.GET_NATIVE_TASK_CHANGES, { ...scope, offset });
      if (token !== request.current) return;
      if (!page.workspace || page.workspace.worktreeId !== workspace.worktreeId || page.changes?.manifestSha256 !== changes?.manifestSha256 || page.files.length > 100 || (page.nextOffset !== null && (page.nextOffset !== offset + page.files.length || page.files.length === 0))) throw new Error(t('delegation.invalidChangePage'));
      setFiles(previous => [...previous, ...page.files]);
      setOffset(page.nextOffset);
    } catch (reason) { if (token === request.current) setError(String(reason)); }
    finally { if (token === request.current) setLoading(false); }
  };
  const open = async (target: 'worktree' | 'saved_changes') => {
    setOpening(target); setError('');
    try { await send(MessageType.OPEN_NATIVE_TASK_FOLDER, { ...scope, target }); }
    catch (reason) { setError(String(reason)); }
    finally { setOpening(null); }
  };
  const previewApply = async () => {
    setApplying(true); setError(''); setApplyNotice('');
    try { setApply(await send<NativeTaskApplyPreview>(MessageType.PREVIEW_NATIVE_TASK_APPLY, { ...scope })); }
    catch (reason) { setError(String(reason)); }
    finally { setApplying(false); }
  };
  const confirmApply = async () => {
    if (!apply?.applyId) return;
    setApplying(true); setError('');
    try {
      const result = await send<NativeTaskApplyResult>(MessageType.APPLY_NATIVE_TASK_RESULT, { ...scope, applyId: apply.applyId });
      setApply(null);
      setApplyNotice(t('delegation.applyApplied', { count: result.files.length }));
      setFiles([]); setOffset(0);
    } catch (reason) { setError(String(reason)); }
    finally { setApplying(false); }
  };
  return <section aria-label={t('delegation.changes')} className="space-y-2">
    <h3 className="text-sm font-semibold">{t('delegation.changes')}</h3>
    {!workspace ? <p className="text-xs text-text-secondary">{t(task.readOnly ? 'delegation.readOnlyInPlace' : 'delegation.legacySharedWorkspace')}</p> : <>
      <p className="text-xs font-medium">{t(`delegation.worktreeState.${workspace.state}`)}</p>
      <p className="break-all text-xs">{t('delegation.sourceProject')}: {workspace.sourceCwd}</p>
      <p className="break-all text-xs">{t('delegation.retainedWorktree')}: {workspace.path}</p>
      {workspace.sourceHead && <p className="break-all text-xs">{t('delegation.sourceHead')}: {workspace.sourceHead}</p>}
      {workspace.preparedAt && <p className="text-xs">{t('delegation.snapshotAt')}: <time dateTime={workspace.preparedAt}>{new Date(workspace.preparedAt).toLocaleString()}</time></p>}
      {workspace.fileCount !== undefined && <p className="text-xs">{t('delegation.snapshotFiles', { count: workspace.fileCount, bytes: workspace.totalBytes ?? 0 })}</p>}
      {workspace.inheritedDirtyPathCount !== undefined && <p className="text-xs">{t('delegation.inheritedDirty', { count: workspace.inheritedDirtyPathCount })}</p>}
      <p className="text-xs text-text-secondary">{t('delegation.ignoredExcluded')}</p>
      <p className="text-xs text-text-secondary">{t('delegation.unapplied')}</p>
      <p className="text-xs text-text-secondary">{t('delegation.retainedOnDelete')}</p>
      <p className="text-xs text-text-secondary">{t('delegation.notSandbox')}</p>
      {workspace.error && <p role="alert" className="text-xs text-state-error-fg">{workspace.error}</p>}
      <div className="flex flex-wrap gap-2">
        <button type="button" className={button} disabled={!availability?.worktreeAvailable || opening !== null} title={availability?.worktreeError} onClick={() => { void open('worktree'); }}>{t('delegation.openWorktree')}</button>
        <button type="button" className={button} disabled={!availability?.savedChangesAvailable || opening !== null} title={availability?.savedChangesError} onClick={() => { void open('saved_changes'); }}>{t('delegation.openSavedChanges')}</button>
      </div>
      {availability?.worktreeError && <p className="text-xs text-state-warning-fg">{availability.worktreeError}</p>}
      {availability?.savedChangesError && <p className="text-xs text-state-warning-fg">{availability.savedChangesError}</p>}
      <p className="text-xs">{changes ? t(`delegation.captureState.${changes.state}`) : t('delegation.capturePending')}{changes?.changedFiles !== undefined ? ` · ${t('delegation.childChangeCount', { count: changes.changedFiles })}` : ''}</p>
      {changes?.capturedAt && <p className="text-xs">{t('delegation.capturedAt')}: <time dateTime={changes.capturedAt}>{new Date(changes.capturedAt).toLocaleString()}</time></p>}
      {changes?.error && <p role="alert" className="text-xs text-state-error-fg">{changes.error}</p>}
      {changes?.state === 'ready' && <>
        {files.map(file => <button type="button" key={file.fileId} className="block w-full break-all rounded border border-border-subtle p-2 text-start text-xs hover:bg-surface-hover" onClick={() => setSelected(file.fileId)}>{file.path} · {t(`delegation.changeType.${file.change}`)}</button>)}
        {offset !== null && <button type="button" className={button} disabled={loading} onClick={() => { void load(); }}>{t(files.length ? 'delegation.moreChanges' : 'delegation.loadChanges')}</button>}
        {offset === null && files.length === 0 && <p className="text-xs text-text-secondary">{t('delegation.noChildChanges')}</p>}
        {selectedFile && <SavedFile key={`${changes.manifestSha256}:${selectedFile.fileId}`} file={selectedFile} scope={scope} />}
        <div data-native-task-apply className="space-y-2 rounded border border-border-subtle p-2">
          <h4 className="text-xs font-semibold">{t('delegation.applyHeading')}</h4>
          <p className="text-xs text-text-secondary">{t('delegation.applyRestorable')}</p>
          {!apply && <button type="button" className={button} disabled={applying} onClick={() => { void previewApply(); }}>{t('delegation.applyPreview')}</button>}
          {apply && <>
            <p className="text-xs text-text-secondary">{t('delegation.applyExactDiff')}</p>
            {apply.files.length === 0 && <p className="text-xs text-text-secondary">{apply.message ?? t('delegation.applyNoFiles')}</p>}
            {apply.message && apply.files.length > 0 && <p className="text-xs text-text-secondary">{apply.message}</p>}
            {apply.files.map(file => <details key={file.path} open className="rounded border border-border-subtle p-2">
              <summary className="cursor-pointer break-all text-xs font-semibold">{file.path} · {t(`delegation.changeType.${file.change}`)}</summary>
              {file.conflict
                ? <p role="alert" className="mt-1 text-xs text-state-error-fg">{t('delegation.applyConflict', { reason: file.conflict })}</p>
                : <div className="mt-2 grid grid-cols-1 gap-2 sm:grid-cols-2">
                    <div><p className="text-xs font-semibold">{t('native.before')}</p><pre className="max-h-60 overflow-auto whitespace-pre-wrap break-words text-xs" dir="ltr">{file.beforeText}</pre></div>
                    <div><p className="text-xs font-semibold">{t('native.after')}</p><pre className="max-h-60 overflow-auto whitespace-pre-wrap break-words text-xs" dir="ltr">{file.afterText}</pre></div>
                  </div>}
            </details>)}
            {apply.conflicts.length > 0 && <ul className="list-disc ps-4 text-xs text-state-error-fg">{apply.conflicts.map(conflict => <li key={`${conflict.path}:${conflict.reason}`} className="break-all">{conflict.path}: {conflict.reason}</li>)}</ul>}
            <div className="flex flex-wrap gap-2">
              <button type="button" className={button} disabled={!apply.canApply || applying} onClick={() => { void confirmApply(); }}>{t('delegation.applyConfirm')}</button>
              <button type="button" className={button} disabled={applying} onClick={() => setApply(null)}>{t('delegation.applyCancel')}</button>
            </div>
            {!apply.canApply && <p className="text-xs text-text-secondary">{t('delegation.applyBlocked')}</p>}
          </>}
          {applyNotice && <p role="status" className="text-xs text-state-success-fg">{applyNotice}</p>}
        </div>
      </>}
      {error && <p role="alert" className="text-xs text-state-error-fg">{error}</p>}
    </>}
  </section>;
}
