import { useEffect, useRef, useState } from 'react';
import { ChevronRightIcon, PlusIcon, TrashIcon } from '@heroicons/react/24/outline';
import { MessageType, type NativeMemoryProject, type NativeProjectMemoryEntry } from '@/shared';
import { useTranslation } from '@/i18n';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { AddEntryForm } from './AddEntryForm';
import { FOCUS, button, heading, iconButton, inlineText, keyChip, quietButton, shortDate, type RunMemory } from './shared';

interface EntryProps {
  entry: NativeProjectMemoryEntry;
  busy: boolean;
  run: RunMemory;
}

function ProjectEntryRow({ entry, busy, run }: EntryProps) {
  const { t, i18n } = useTranslation('settings');
  const [summary, setSummary] = useState(entry.summary);
  const date = shortDate(entry.updatedAt ?? entry.createdAt, i18n?.language);
  const uses = entry.uses?.count ?? 0;
  return (
    <li data-memory-project-entry={entry.key} className="py-3">
      <div className="flex flex-wrap items-center gap-2">
        <span dir="ltr" className={keyChip}>{entry.key}</span>
        <span className={`shrink-0 rounded-md border px-1.5 py-0.5 text-xs ${entry.type === 'rule'
          ? 'border-border-default text-text-secondary'
          : 'border-transparent bg-surface-hover text-text-secondary'}`}>
          {t(entry.type === 'rule' ? 'memory.rule' : 'memory.note')}
        </span>
        {entry.source === 'chat' && <span className="shrink-0 text-xs text-text-secondary">{t('memory.fromChat')}</span>}
        {entry.source === 'harness' && <span className="shrink-0 text-xs text-text-secondary">{t('memory.fromApp')}</span>}
        {date && <span className="shrink-0 text-xs text-text-tertiary">{t('memory.changed', { date })}</span>}
        {uses > 0 && <span className="shrink-0 text-xs text-text-tertiary">{t('memory.used', { count: uses })}</span>}
        <button
          type="button"
          disabled={busy}
          aria-label={`${t('memory.delete')}: ${entry.key}`}
          title={t('memory.delete')}
          onClick={() => { void run(MessageType.DELETE_NATIVE_MEMORY_ENTRY, { key: entry.key, folder: entry.folder }); }}
          className={`ms-auto ${iconButton}`}
        >
          <TrashIcon aria-hidden className="h-4 w-4" />
        </button>
      </div>
      {/* One line, as an every-chat entry is: Enter leaves the field, and leaving it saves. */}
      <textarea
        value={summary}
        title={entry.summary}
        aria-label={`${t('memory.text')}: ${entry.key}`}
        rows={1}
        disabled={busy}
        onChange={(event) => setSummary(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Enter' && !event.nativeEvent.isComposing) {
            event.preventDefault();
            event.currentTarget.blur();
          }
        }}
        onBlur={() => {
          if (summary.trim() !== entry.summary) {
            void run(MessageType.UPDATE_NATIVE_MEMORY_ENTRY, { key: entry.key, text: summary, folder: entry.folder });
          }
        }}
        className={inlineText}
      />
    </li>
  );
}

interface GroupProps {
  project: NativeMemoryProject;
  busy: boolean;
  revision: number;
  run: RunMemory;
}

function ProjectGroup({ project, busy, revision, run }: GroupProps) {
  const { t } = useTranslation('settings');
  const { confirm, confirmDialog } = useConfirmDialog();
  const [open, setOpen] = useState(false);
  const [adding, setAdding] = useState(false);
  const addRef = useRef<HTMLButtonElement>(null);
  const wasAdding = useRef(false);
  const bodyId = `memory-project-${project.id}`;

  // The form is gone once it closes; focus goes back to the button that opened it.
  useEffect(() => {
    if (wasAdding.current && !adding) addRef.current?.focus();
    wasAdding.current = adding;
  }, [adding]);

  const deleteArchive = async () => {
    const confirmed = await confirm({
      title: t('memory.deleteArchiveTitle', { name: project.name }),
      message: t('memory.deleteArchiveBody', { count: project.archived }),
      confirmLabel: t('memory.deleteArchive'),
      variant: 'danger',
    });
    if (confirmed) await run(MessageType.DELETE_NATIVE_MEMORY_ARCHIVE, { folder: project.id });
  };

  return (
    <li data-memory-project={project.id} className="py-1">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={bodyId}
        onClick={() => setOpen(value => !value)}
        className={`-mx-2 flex w-[calc(100%+1rem)] items-center gap-2 rounded-lg px-2 py-2 text-start transition-colors hover:bg-surface-hover ${FOCUS}`}
      >
        <ChevronRightIcon aria-hidden className={`h-4 w-4 shrink-0 text-text-tertiary transition-transform ${open ? 'rotate-90' : 'rtl:rotate-180'}`} />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm text-text-primary"><bdi>{project.name}</bdi></span>
          {project.paths[0] && <span dir="ltr" title={project.paths.join('\n')} className="block truncate text-start text-xs text-text-tertiary">{project.paths[0]}</span>}
        </span>
        <span className="shrink-0 text-xs text-text-tertiary">{t('memory.projectCount', { count: project.entries.length })}</span>
      </button>
      {open && (
        <div id={bodyId} className="pb-3 ps-6">
          {project.entries.length > 0 && (
            <ul className="m-0 list-none divide-y divide-border-subtle p-0">
              {project.entries.map(entry => (
                <ProjectEntryRow
                  key={`${entry.folder}:${entry.key}:${entry.updatedAt ?? ''}:${revision}`}
                  entry={entry}
                  busy={busy}
                  run={run}
                />
              ))}
            </ul>
          )}
          {project.problems.length > 0 && (
            <div data-memory-problems className="mt-2 rounded-lg bg-surface-hover px-3 py-2 text-xs text-state-warning-fg">
              <p className="m-0">{t('memory.problems')}</p>
              <ul className="m-0 mt-1 list-none space-y-0.5 p-0">
                {project.problems.map(problem => (
                  <li key={problem.file} className="break-words">
                    <span dir="ltr" className="font-mono">{problem.file}</span>: {problem.reason}
                  </li>
                ))}
              </ul>
            </div>
          )}
          <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
            <p className="m-0 flex flex-wrap items-center gap-2 text-xs text-text-tertiary">
              {project.archived > 0 && <>
                <span>{t('memory.archived', { count: project.archived })}</span>
                <button type="button" disabled={busy} onClick={() => void deleteArchive()} className={`${quietButton} px-2 py-1 text-xs`}>
                  {t('memory.deleteArchive')}
                </button>
              </>}
            </p>
            {!adding && (
              <button ref={addRef} type="button" disabled={busy} onClick={() => setAdding(true)} className={button}>
                <PlusIcon aria-hidden className="h-4 w-4" />
                {t('memory.addRule')}
              </button>
            )}
          </div>
          {adding && (
            <AddEntryForm
              busy={busy}
              onAdd={(key, text) => run(MessageType.CREATE_NATIVE_MEMORY_ENTRY, { key, text, folder: project.id, type: 'rule' })}
              onClose={() => setAdding(false)}
            />
          )}
        </div>
      )}
      {confirmDialog}
    </li>
  );
}

interface Props {
  projects: NativeMemoryProject[];
  busy: boolean;
  revision: number;
  run: RunMemory;
}

/**
 * Memory kept for one project folder: its rules and its notes (what went wrong before and what fixed
 * it). A removed or replaced entry goes to the project's archive, which only the user empties here.
 */
export function MemoryProjects({ projects, busy, revision, run }: Props) {
  const { t } = useTranslation('settings');
  return (
    <section data-memory-projects aria-label={t('memory.projectsTitle')} className="mt-6">
      <h3 className={heading}>{t('memory.projectsTitle')}</h3>
      <p className="m-0 mt-0.5 text-xs text-text-tertiary">{t('memory.projectsDescription')}</p>
      {projects.length === 0
        ? <p className="m-0 mt-3 rounded-lg border border-dashed border-border-default px-3 py-5 text-center text-sm text-text-secondary">{t('memory.projectsEmpty')}</p>
        : <ul className="m-0 mt-2 list-none divide-y divide-border-subtle p-0">
          {projects.map(project => <ProjectGroup key={project.id} project={project} busy={busy} revision={revision} run={run} />)}
        </ul>}
    </section>
  );
}
