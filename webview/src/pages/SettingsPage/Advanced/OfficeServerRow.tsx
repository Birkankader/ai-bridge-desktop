import { useEffect, useState } from 'react';
import { SettingRow } from '../common';
import { useTranslation } from '@/i18n';
import { useOffice } from '@/pages/OfficePage/useOffice';

/**
 * The address of the office server: the user's own, saved when the field is left, or empty for the
 * one built into this version.
 */
export function OfficeServerRow() {
  const { t, i18n } = useTranslation(['settings', 'office']);
  const { view, update } = useOffice();
  const custom = view?.customUrl ?? '';
  const [draft, setDraft] = useState(custom);
  const [state, setState] = useState<'idle' | 'saving' | 'saved' | 'error'>('idle');
  const [reason, setReason] = useState('');

  // The first answer, or a change from another window.
  useEffect(() => {
    setDraft(custom);
  }, [custom]);

  const commit = async () => {
    const url = draft.trim();
    if (!view || state === 'saving' || url === custom) return;
    setState('saving');
    setReason('');
    try {
      await update({ url: url === '' ? null : url });
      setState('saved');
    } catch (caught) {
      setReason(caught instanceof Error ? caught.message : String(caught));
      setState('error');
    }
  };

  const builtIn = view?.builtInUrl ?? '';
  return (
    <SettingRow stacked label={t('officeRoom.serverLabel')} description={t('officeRoom.serverDescription')}>
      <input
        type="url"
        aria-label={t('officeRoom.serverLabel')}
        value={draft}
        placeholder={builtIn || t('office:settings.server.placeholder')}
        onChange={event => { setDraft(event.target.value); setState('idle'); }}
        onBlur={() => void commit()}
        onKeyDown={event => { if (event.key === 'Enter') void commit(); }}
        disabled={!view}
        // Not disabled while it saves: Enter would take the focus out of the field.
        readOnly={state === 'saving'}
        spellCheck={false}
        className="w-full rounded border border-border-control bg-surface-overlay px-3 py-1.5 text-sm"
      />
      <p className="mt-1 min-h-4 text-xs text-text-tertiary">
        {view && (builtIn ? t('office:settings.server.builtIn', { url: builtIn }) : t('office:settings.server.noBuiltIn'))}
      </p>
      {typeof view?.organizationAt === 'number' && (
        <p className="mt-1 text-xs text-text-tertiary">
          {t('office:settings.server.organization', { date: new Date(view.organizationAt).toLocaleDateString(i18n.language) })}
        </p>
      )}
      {state === 'saved' && <p role="status" className="mt-1 text-xs text-text-secondary">{t('office:settings.server.saved')}</p>}
      {state === 'error' && <p role="alert" className="mt-1 text-xs text-state-error-fg">{reason}</p>}
    </SettingRow>
  );
}
