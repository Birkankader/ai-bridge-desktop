import { useState } from 'react';
import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useTranslation } from '@/i18n';
import { useOffice } from '@/pages/OfficePage/useOffice';

/**
 * The office on or off. It is on unless the user turned it off; turning it off leaves the office
 * server at once, so the user's desk goes empty for everyone.
 */
export function OfficeRow() {
  const { t } = useTranslation('settings');
  const { view, error, update } = useOffice();
  const [busy, setBusy] = useState(false);
  const label = t('officeRoom.label');
  const problem = error ?? view?.notice ?? null;

  const change = (enabled: boolean) => {
    setBusy(true);
    void update({ enabled, informed: true }).catch(() => undefined).finally(() => setBusy(false));
  };

  return (
    <SettingRow
      label={label}
      description={(
        <>
          {t('officeRoom.description')}
          {problem && <span role="alert" className="mt-1 block text-state-error-fg">{problem}</span>}
        </>
      )}
    >
      <ToggleSwitch checked={view?.enabled ?? false} onChange={change} disabled={busy || !view} ariaLabel={label} />
    </SettingRow>
  );
}
