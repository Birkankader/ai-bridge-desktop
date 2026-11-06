import { useEffect, useState } from 'react';
import { ArrowLeftIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { MessageType, type NativeSkillDetail } from '@/shared';
import { quietButton } from '../styles';
import { skillNotes } from './SkillCard';
import type { Skills } from './useSkills';

/**
 * One skill at `skills/<name>`, as it is: where it comes from, how it starts, its own files and its
 * exact `SKILL.md`. Nothing here changes it.
 *
 * This is the seam for the skill editor: it replaces this component at the same path, in
 * `SkillsTab`, with the same props (the skill's name, the tab's list and the way back), the way
 * `AgentEditor` sits in the Agents tab. The core's messages for it are already there
 * (`CREATE/UPDATE/DELETE/IMPORT_NATIVE_SKILL`, the file messages, `NativeSkillDetail`).
 */
export function SkillView({ name, skills, onBack }: { name: string; skills: Skills; onBack: () => void }) {
  const { t } = useTranslation('teams');
  const { send } = skills;
  const [detail, setDetail] = useState<NativeSkillDetail | null>(null);
  const [error, setError] = useState('');
  // A push reloads the list; the shown skill is read again with it.
  const listed = skills.list?.skills.find(skill => skill.name === name);

  useEffect(() => {
    let current = true;
    send<NativeSkillDetail>(MessageType.GET_NATIVE_SKILL, { name })
      .then(next => { if (current) { setDetail(next); setError(''); } })
      .catch((caught: unknown) => { if (current) setError(caught instanceof Error ? caught.message : String(caught)); });
    return () => { current = false; };
  }, [send, name, listed]);

  const back = (
    <button type="button" onClick={onBack} className={`${quietButton} inline-flex items-center gap-1.5`}>
      <ArrowLeftIcon aria-hidden="true" className="h-4 w-4 rtl:-scale-x-100" />
      {t('skills.view.back')}
    </button>
  );
  if (!detail) {
    return (
      <div data-skill-view={name} className="space-y-3">
        {back}
        {error
          ? <p role="status" className="m-0 text-sm text-state-error-fg">{error}</p>
          : <p role="status" className="m-0 text-sm text-text-secondary">{t('skills.view.loading')}</p>}
      </div>
    );
  }
  const notes = listed && !listed.problem ? skillNotes(listed, t) : [];
  return (
    <div data-skill-view={name} className="space-y-4">
      {back}
      <div>
        <h2 title={detail.name} className="m-0 truncate text-start text-[1.0769rem] font-semibold text-text-primary">
          <span dir="ltr" className="font-mono">{detail.userInvocable ? `/${detail.name}` : detail.name}</span>
        </h2>
        <p className="m-0 mt-0.5 text-xs text-text-tertiary">
          {detail.source === 'plugin' ? t('skills.source.plugin', { plugin: detail.plugin ?? '' }) : t(`skills.source.${detail.source}`)}
        </p>
      </div>
      {detail.problem && <p role="status" className="m-0 text-sm text-state-warning-fg">{t(`skills.problem.${detail.problem}`)}</p>}
      {detail.description && <p className="m-0 break-words text-sm text-text-primary">{detail.description}</p>}
      {notes.length > 0 && (
        <ul className="m-0 list-disc space-y-0.5 ps-5 text-xs text-text-secondary">
          {notes.map(note => <li key={note} dir="auto">{note}</li>)}
        </ul>
      )}
      {detail.files.length > 0 && (
        <section className="space-y-1">
          <h3 className="m-0 text-xs font-medium text-text-secondary">{t('skills.view.files')}</h3>
          <ul className="m-0 list-none space-y-0.5 p-0">
            {detail.files.map(file => (
              <li key={file.path} dir="ltr" className="break-all text-start font-mono text-xs text-text-primary">{file.path}</li>
            ))}
          </ul>
        </section>
      )}
      <details data-skill-file className="rounded-[10px] border border-border-subtle p-2.5">
        <summary className="cursor-pointer text-sm font-medium text-text-primary">{t('skills.view.file')}</summary>
        {detail.path && <p dir="ltr" className="m-0 mt-2 break-all text-start font-mono text-xs text-text-secondary">{detail.path}</p>}
        {detail.text !== null
          ? <pre dir="ltr" className="m-0 mt-2 max-h-80 overflow-auto whitespace-pre-wrap break-words rounded-md bg-surface-sunken p-2 text-start font-mono text-xs text-text-primary">{detail.text}</pre>
          : <p className="m-0 mt-2 text-xs text-text-secondary">{t('skills.view.fileUnavailable')}</p>}
      </details>
    </div>
  );
}
