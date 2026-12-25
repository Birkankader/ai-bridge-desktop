import { useState } from 'react';
import { PencilSquareIcon, TrashIcon } from '@heroicons/react/24/outline';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { isRemotePage } from '@/config/environment';
import { useTranslation } from '@/i18n';
import type { VoiceRoutine } from '@/pages/VoiceControlPage/types';
import { stepText } from '@/pages/VoiceControlPage/stepText';
import { SettingListGroup, SettingSection } from '../common';
import { RoutineEditor } from './RoutineEditor';
import { useVoicePanel } from './useVoicePanel';

function Item({ title, detail, onDelete, onEdit }: { title: string; detail?: string; onDelete?: () => void; onEdit?: () => void }) {
  const { t } = useTranslation('voice');
  return (
    <li className="flex items-start gap-3 border-b border-border-default py-2 last:border-b-0">
      <span className="min-w-0 flex-1">
        <span className="block break-words text-sm text-text-primary">{title}</span>
        {detail && <span className="line-clamp-2 text-caption text-text-tertiary" title={detail}>{detail}</span>}
      </span>
      {onEdit && (
        <button type="button" className={ICON_BUTTON_CLASS} aria-label={t('settings.edit', { name: title })} title={t('settings.edit', { name: title })} onClick={onEdit}>
          <PencilSquareIcon className="h-4 w-4" aria-hidden="true" />
        </button>
      )}
      {onDelete && (
        <button type="button" className={ICON_BUTTON_CLASS} aria-label={t('settings.delete', { name: title })} title={t('settings.delete', { name: title })} onClick={onDelete}>
          <TrashIcon className="h-4 w-4" aria-hidden="true" />
        </button>
      )}
    </li>
  );
}

/** A list with nothing in it, in one line. */
function None({ children }: { children: string }) {
  return <li className="py-2 text-label text-text-tertiary">{children}</li>;
}

/** The commands of the history that are shown until all are asked for. */
const SHOWN = 5;

/** What voice control keeps, in one box: its routines, what it was asked to remember, and what was said to it. */
export function VoiceMemoryPanel() {
  const { t, i18n } = useTranslation('voice');
  const { data, config, problem, run, edit, clearHistory } = useVoicePanel();
  const [all, setAll] = useState(false);
  // The id of the routine being changed; an empty one is new.
  const [editing, setEditing] = useState<string | null>(null);
  if (!data || !config) return null;
  const here = !isRemotePage();
  const history = [...data.history].reverse();
  const when = (at: string) => new Date(at).toLocaleString(i18n.language, { dateStyle: 'short', timeStyle: 'short' });
  const editor = (routine?: VoiceRoutine) => (
    <RoutineEditor key={routine?.id ?? ''} routine={routine}
      taken={config.routines.filter(entry => entry.id !== routine?.id).map(entry => entry.name)}
      onCancel={() => setEditing(null)}
      problem={problem}
      onSave={async saved => {
        const done = await run(() => edit(({ routines }) => ({
          routines: routines.some(entry => entry.id === saved.id)
            ? routines.map(entry => (entry.id === saved.id ? saved : entry)) : [...routines, saved],
        })));
        if (done) setEditing(null);
      }} />
  );
  return (
    <SettingSection title={t('settings.keptTitle')}>
      <div className="pb-4">
        {problem && editing === null && <p role="alert" className="py-2 text-sm text-state-error-fg">{problem}</p>}
        <SettingListGroup title={t('settings.routines')} description={t('settings.routinesHint')} action={here && editing === null && (
          <Button size="sm" onClick={() => setEditing('')}>{t('settings.routineNew')}</Button>
        )}>
          {editing === '' && editor()}
          <ul>
            {config.routines.map(routine => (editing === routine.id ? <li key={routine.id}>{editor(routine)}</li> : (
              <Item key={routine.id} title={routine.name}
                detail={[...routine.commands, ...routine.steps.map(step => stepText(t, step))].join(' → ')}
                // Steps that were shown are not text; those are taught again.
                onEdit={here && routine.steps.length === 0 ? () => setEditing(routine.id) : undefined}
                onDelete={here ? () => void run(() => edit(({ routines }) => ({ routines: routines.filter(entry => entry.id !== routine.id) }))) : undefined} />
            )))}
            {config.routines.length === 0 && editing === null && <None>{t('settings.routinesNone')}</None>}
          </ul>
        </SettingListGroup>
        <SettingListGroup title={t('settings.memories')} description={t('settings.memoriesHint')}>
          <ul>
            {config.memories.map(memory => (
              <Item key={memory.id} title={memory.text} detail={memory.app && t('settings.memoryApp', { app: memory.app })}
                onDelete={here ? () => void run(() => edit(({ memories }) => ({ memories: memories.filter(entry => entry.id !== memory.id) }))) : undefined} />
            ))}
            {config.memories.length === 0 && <None>{t('settings.memoriesNone')}</None>}
          </ul>
        </SettingListGroup>
        <SettingListGroup title={t('settings.history')} description={t('settings.historyHint')} action={here && history.length > 0 && (
          <Button variant="quiet" size="sm" onClick={() => void run(clearHistory)}>{t('settings.historyClear')}</Button>
        )}>
          <ul>
            {(all ? history : history.slice(0, SHOWN)).map((entry, index) => (
              <Item key={`${entry.at}-${index}`} title={entry.text} detail={[when(entry.at), entry.answer].filter(Boolean).join(' · ')} />
            ))}
            {history.length === 0 && <None>{t('settings.historyNone')}</None>}
          </ul>
          {!all && history.length > SHOWN && <Button variant="quiet" size="sm" className="my-2" onClick={() => setAll(true)}>{t('settings.historyAll', { count: history.length })}</Button>}
        </SettingListGroup>
      </div>
    </SettingSection>
  );
}
