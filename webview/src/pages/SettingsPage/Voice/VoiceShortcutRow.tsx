import { useState } from 'react';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import { VoiceSetting } from './VoiceSetting';

/** The keys of [event] as the core names a shortcut, or null while only modifiers are down. */
export function shortcutOf(event: Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey'>): string | null {
  const key = /^Key([A-Z])$/.exec(event.code)?.[1] ?? /^Digit(\d)$/.exec(event.code)?.[1]
    ?? /^(F\d{1,2})$/.exec(event.code)?.[1] ?? (event.code === 'Space' ? 'Space' : null);
  if (!key || !(event.ctrlKey || event.altKey || event.metaKey)) return null;
  return [event.ctrlKey && 'Ctrl', event.altKey && 'Alt', event.shiftKey && 'Shift', event.metaKey && 'Win', key].filter(Boolean).join('+');
}

function ShortcutField({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const { t } = useTranslation('voice');
  const [waiting, setWaiting] = useState(false);
  const shown = waiting ? t('settings.shortcutPress') : value || t('settings.shortcutNone');
  return (
    <div className="flex items-center gap-2">
      <button
        type="button"
        className="min-w-[128px] rounded border border-border-control bg-surface-overlay px-3 py-1 text-center font-mono text-sm"
        aria-label={`${t('settings.shortcut')}: ${shown}`}
        onClick={() => setWaiting(true)}
        onBlur={() => setWaiting(false)}
        onKeyDown={event => {
          if (!waiting) return;
          if (event.key === 'Tab') return;
          event.preventDefault();
          event.stopPropagation();
          if (event.key === 'Escape') { setWaiting(false); return; }
          const keys = shortcutOf(event.nativeEvent);
          if (keys) { setWaiting(false); onChange(keys); }
        }}
      >
        {shown}
      </button>
      {value && <Button variant="quiet" size="sm" onClick={() => onChange('')}>{t('settings.shortcutClear')}</Button>}
    </div>
  );
}

/** The key that opens the bar from any program. Another program may hold it, and then the row says so. */
export function VoiceShortcutRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.shortcut')} description={({ data }) => (
      <>
        {t('settings.shortcutHint')}
        {data.shortcutError && <span role="alert" className="block text-state-error-fg">{data.shortcutError}</span>}
      </>
    )}>
      {({ config, set }) => <ShortcutField value={config.shortcut} onChange={shortcut => set({ shortcut })} />}
    </VoiceSetting>
  );
}
