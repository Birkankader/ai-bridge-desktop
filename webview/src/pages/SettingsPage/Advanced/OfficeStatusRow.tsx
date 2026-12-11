import { useState } from 'react';
import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useTranslation } from '@/i18n';
import { useOffice } from '@/pages/OfficePage/useOffice';

/**
 * Whether the office says the user is away from the computer and what their calendar holds now. On
 * unless the user turned it off; off, the app neither reads the idle time nor asks Outlook.
 */
export function OfficeStatusRow() {
  const { t } = useTranslation('settings');
  const { view, update } = useOffice();
  const [busy, setBusy] = useState(false);
  const label = t('officeRoom.statusLabel');

  const change = (shareStatus: boolean) => {
    setBusy(true);
    void update({ shareStatus }).catch(() => undefined).finally(() => setBusy(false));
  };

  return (
    <SettingRow label={label} description={t('officeRoom.statusDescription')}>
      <ToggleSwitch
        checked={view?.shareStatus ?? true}
        onChange={change}
        disabled={busy || !view || !view.enabled || view.shareStatus === undefined}
        ariaLabel={label}
      />
    </SettingRow>
  );
}
