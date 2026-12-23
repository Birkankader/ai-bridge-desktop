import { useState } from 'react';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import type { VoiceRoutine } from '@/pages/VoiceControlPage/types';

const FIELD = 'w-full rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm';

interface Props {
  /** The routine to change; none makes a new one. */
  routine?: VoiceRoutine;
  /** The names of the others, which this one may not take. */
  taken: string[];
  onSave: (routine: VoiceRoutine) => void;
  onCancel: () => void;
}

/** A routine written by hand: a name, and what is said for it, one command a line. */
export function RoutineEditor({ routine, taken, onSave, onCancel }: Props) {
  const { t, i18n } = useTranslation('voice');
  const [name, setName] = useState(routine?.name ?? '');
  const [text, setText] = useState(routine?.commands.join('\n') ?? '');
  const commands = text.split('\n').map(line => line.trim()).filter(Boolean);
  const plain = (value: string) => value.trim().toLocaleLowerCase(i18n.language);
  const double = taken.some(other => plain(other) === plain(name));
  const ready = Boolean(name.trim()) && commands.length > 0 && !double;
  return (
    <form className="grid gap-2 border-b border-border-default py-3" onSubmit={event => {
      event.preventDefault();
      if (!ready) return;
      onSave({
        id: routine?.id ?? crypto.randomUUID(), name: name.trim(), commands, steps: [],
        createdAt: routine?.createdAt ?? new Date().toISOString(),
      });
    }}>
      <input className={FIELD} type="text" autoFocus maxLength={60} value={name} onChange={event => setName(event.target.value)}
        aria-label={t('settings.routineName')} placeholder={t('settings.routineName')} />
      <textarea className={FIELD} rows={4} value={text} onChange={event => setText(event.target.value)}
        aria-label={t('settings.routineCommands')} placeholder={t('settings.routineExample')} />
      <p className={`text-caption ${double ? 'text-status-error' : 'text-text-tertiary'}`}>{t(double ? 'settings.routineTaken' : 'settings.routineBlank')}</p>
      <div className="flex justify-end gap-2">
        <Button variant="quiet" size="sm" onClick={onCancel}>{t('settings.routineCancel')}</Button>
        <Button variant="primary" size="sm" type="submit" disabled={!ready}>{t('settings.routineSave')}</Button>
      </div>
    </form>
  );
}
