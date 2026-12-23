import { useState } from 'react';
import { PencilSquareIcon, TrashIcon } from '@heroicons/react/24/outline';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { useTranslation } from '@/i18n';
import type { VoiceRoutine } from '@/pages/VoiceControlPage/types';
import { stepText } from '@/pages/VoiceControlPage/stepText';
import { SettingSection } from '../common';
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

/** What voice control keeps: things to remember, routines, and what was said to it. */
export function VoiceMemoryPanel() {
  const { t, i18n } = useTranslation('voice');
  const { data, config, problem, set, run, clearHistory } = useVoicePanel();
  const [all, setAll] = useState(false);
  // The id of the routine being changed; an empty one is new.
  const [editing, setEditing] = useState<string | null>(null);
  if (!data || !config) return null;
  const history = [...data.history].reverse();
  const when = (at: string) => new Date(at).toLocaleString(i18n.language, { dateStyle: 'short', timeStyle: 'short' });
  const editor = (routine?: VoiceRoutine) => (
    <RoutineEditor key={routine?.id ?? ''} routine={routine}
      taken={config.routines.filter(entry => entry.id !== routine?.id).map(entry => entry.name)}
      onCancel={() => setEditing(null)}
      onSave={saved => {
        setEditing(null);
        set({ routines: routine ? config.routines.map(entry => (entry.id === saved.id ? saved : entry)) : [...config.routines, saved] });
      }} />
  );
  return (
    <>
      {problem && <p role="alert" className="py-2 text-sm text-status-error">{problem}</p>}
      <SettingSection title={t('settings.routines')} description={t('settings.routinesHint')} titleAction={editing === null && (
        <Button size="sm" onClick={() => setEditing('')}>{t('settings.routineNew')}</Button>
      )}>
        {editing === '' && editor()}
        <ul>
          {config.routines.map(routine => (editing === routine.id ? <li key={routine.id}>{editor(routine)}</li> : (
            <Item key={routine.id} title={routine.name}
              detail={[...routine.commands, ...routine.steps.map(step => stepText(t, step))].join(' → ')}
              // Steps that were shown are not text; those are taught again.
              onEdit={routine.steps.length === 0 ? () => setEditing(routine.id) : undefined}
              onDelete={() => set({ routines: config.routines.filter(entry => entry.id !== routine.id) })} />
          )))}
          {config.routines.length === 0 && editing === null && <li className="py-3 text-sm text-text-secondary">{t('settings.routinesNone')}</li>}
        </ul>
      </SettingSection>
      <SettingSection title={t('settings.memories')} description={t('settings.memoriesHint')}>
        <ul>
          {config.memories.map(memory => (
            <Item key={memory.id} title={memory.text} detail={memory.app && t('settings.memoryApp', { app: memory.app })} onDelete={() => set({ memories: config.memories.filter(entry => entry.id !== memory.id) })} />
          ))}
          {config.memories.length === 0 && <li className="py-3 text-sm text-text-secondary">{t('settings.memoriesNone')}</li>}
        </ul>
      </SettingSection>
      <SettingSection title={t('settings.history')} description={t('settings.historyHint')} titleAction={history.length > 0 && (
        <Button variant="quiet" size="sm" onClick={() => void run(clearHistory)}>{t('settings.historyClear')}</Button>
      )}>
        <ul>
          {(all ? history : history.slice(0, 10)).map((entry, index) => (
            <Item key={`${entry.at}-${index}`} title={entry.text} detail={[when(entry.at), entry.answer].filter(Boolean).join(' · ')} />
          ))}
          {history.length === 0 && <li className="py-3 text-sm text-text-secondary">{t('settings.historyNone')}</li>}
        </ul>
        {!all && history.length > 10 && <Button variant="quiet" size="sm" className="my-2" onClick={() => setAll(true)}>{t('settings.historyAll', { count: history.length })}</Button>}
      </SettingSection>
    </>
  );
}
