import { useEffect, useRef, useState } from 'react';
import { PlusIcon, TrashIcon } from '@heroicons/react/24/outline';
import { MessageType, type NativeMemoryHealth, type NativeMemoryProject, type NativeProjectMemoryEntry } from '@/shared';
import { useTranslation } from '@/i18n';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { AddEntryForm } from './AddEntryForm';
import { heading, iconButton, inlineText, keyChip, shortDate, type RunMemory } from './shared';
import { Button } from '@/components/Button';
import { ItemFold } from '../../common';

interface EntryProps {
  entry: NativeProjectMemoryEntry;
  busy: boolean;
  run: RunMemory;
  onDelete: () => void;
}

const HEALTH_BADGE = 'shrink-0 rounded-md bg-surface-hover px-1.5 py-0.5 text-xs text-state-warning-fg';

/** One mark of what Settings points out about an entry, with why in its tooltip. */
function HealthBadge({ mark, similarTo }: { mark: NativeMemoryHealth; similarTo?: string }) {
  const { t } = useTranslation('settings');
  const [label, hint] = mark === 'gone'
    ? [t('memory.healthGone'), t('memory.healthGoneHint')]
    : mark === 'unused'
      ? [t('memory.healthUnused'), t('memory.healthUnusedHint')]
      : mark === 'unhelpful'
        ? [t('memory.healthUnhelpful'), t('memory.healthUnhelpfulHint')]
        : [t('memory.healthSimilar', { key: similarTo ?? '' }), t('memory.healthSimilarHint')];
  return <span data-memory-health={mark} title={hint} className={HEALTH_BADGE}>{label}</span>;
}

/** Whether Settings points anything out about an entry. */
export function needsLook(entry: NativeProjectMemoryEntry): boolean {
  return (entry.health?.length ?? 0) > 0;
}

function ProjectEntryRow({ entry, busy, run, onDelete }: EntryProps) {
  const { t, i18n } = useTranslation('settings');
  const [summary, setSummary] = useState(entry.summary);
  const date = shortDate(entry.updatedAt ?? entry.createdAt, i18n?.language);
  const uses = entry.uses?.count ?? 0;
  // How the command a note was given for went when it ran again.
  const passed = entry.uses?.passed ?? 0;
  const reruns = passed + (entry.uses?.failed ?? 0);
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
        {reruns > 0 && <span data-memory-reruns className="shrink-0 text-xs text-text-tertiary">{t('memory.reruns', { passed, total: reruns })}</span>}
        {(entry.health ?? []).map(mark => <HealthBadge key={mark} mark={mark} similarTo={entry.similarTo} />)}
        {entry.notHelpfulAt && entry.hash && (
          <Button
            size="sm"
            variant="quiet"
            disabled={busy}
            aria-label={`${t('memory.helpfulAgain')}: ${entry.key}`}
            onClick={() => { void run(MessageType.UPDATE_NATIVE_MEMORY_ENTRY_HELPFUL, { folder: entry.folder, key: entry.key, hash: entry.hash, helpful: true }); }}
          >
            {t('memory.helpfulAgain')}
          </Button>
        )}
        <button
          type="button"
          data-memory-project-delete
          disabled={busy}
          aria-label={`${t('memory.delete')}: ${entry.key}`}
          title={t('memory.delete')}
          onClick={onDelete}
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
      {(entry.files?.length ?? 0) > 0 && (
        <p data-memory-files dir="ltr" title={entry.files!.join('\n')} className="m-0 mt-1 truncate text-start text-xs text-text-tertiary">
          {t('memory.filesLabel', { files: entry.files!.join(', ') })}
        </p>
      )}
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
  const [adding, setAdding] = useState(false);
  // Only the entries Settings points something out about, while asked for.
  const [onlyMarked, setOnlyMarked] = useState(false);
  const marked = project.entries.filter(needsLook).length;
  const shown = onlyMarked && marked > 0 ? project.entries.filter(needsLook) : project.entries;
  const addRef = useRef<HTMLButtonElement>(null);
  const wasAdding = useRef(false);

  // The form is gone once it closes; focus goes back to the button that opened it.
  useEffect(() => {
    if (wasAdding.current && !adding) addRef.current?.focus();
    wasAdding.current = adding;
  }, [adding]);

  // What was deleted took its button along: as in the list above, focus goes to the one of the entry
  // now at this index, or to the add button.
  const list = useRef<HTMLUListElement>(null);
  const refocus = useRef<number | 'add' | null>(null);
  useEffect(() => {
    const at = refocus.current;
    if (busy || at === null) return;
    refocus.current = null;
    const left = list.current?.querySelectorAll<HTMLElement>('[data-memory-project-delete]') ?? [];
    const next = at === 'add' ? undefined : left[Math.min(at, left.length - 1)];
    (next ?? addRef.current)?.focus();
  }, [busy]);

  const deleteArchive = async () => {
    const confirmed = await confirm({
      title: t('memory.deleteArchiveTitle', { name: project.name }),
      message: t('memory.deleteArchiveBody', { count: project.archived }),
      confirmLabel: t('memory.deleteArchive'),
      variant: 'danger',
    });
    if (!confirmed) return;
    refocus.current = 'add';
    await run(MessageType.DELETE_NATIVE_MEMORY_ARCHIVE, { folder: project.id });
  };

  return (
    <li data-memory-project={project.id} className="py-1">
      <ItemFold summary={<>
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm text-text-primary"><bdi>{project.name}</bdi></span>
          {project.paths[0] && <span dir="ltr" title={project.paths.join('\n')} className="block truncate text-start text-xs text-text-tertiary">{project.paths[0]}</span>}
        </span>
        <span className="shrink-0 text-xs text-text-tertiary">{t('memory.projectCount', { count: project.entries.length })}</span>
      </>}>
        {marked > 0 && (
          <div className="mb-1 flex justify-end">
            <Button
              variant="quiet"
              size="sm"
              data-memory-needs-look
              aria-pressed={onlyMarked}
              onClick={() => setOnlyMarked(value => !value)}
            >
              {onlyMarked ? t('memory.showAll') : t('memory.needsLook', { count: marked })}
            </Button>
          </div>
        )}
        {shown.length > 0 && (
          <ul ref={list} className="m-0 list-none divide-y divide-border-subtle p-0">
            {shown.map((entry, index) => (
              <ProjectEntryRow
                key={`${entry.folder}:${entry.key}:${entry.updatedAt ?? ''}:${revision}`}
                entry={entry}
                busy={busy}
                run={run}
                onDelete={() => {
                  refocus.current = index;
                  void run(MessageType.DELETE_NATIVE_MEMORY_ENTRY, { key: entry.key, folder: entry.folder });
                }}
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
              <Button variant="quiet" disabled={busy} onClick={() => void deleteArchive()}>
                {t('memory.deleteArchive')}
              </Button>
            </>}
          </p>
          {!adding && (
            <Button variant="line" ref={addRef} disabled={busy} onClick={() => setAdding(true)}>
              <PlusIcon aria-hidden className="h-4 w-4" />
              {t('memory.addRule')}
            </Button>
          )}
        </div>
        {adding && (
          <AddEntryForm
            busy={busy}
            onAdd={(key, text) => run(MessageType.CREATE_NATIVE_MEMORY_ENTRY, { key, text, folder: project.id, type: 'rule' })}
            onClose={() => setAdding(false)}
          />
        )}
      </ItemFold>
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
    <section data-memory-projects aria-label={t('memory.projectsTitle')}>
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
