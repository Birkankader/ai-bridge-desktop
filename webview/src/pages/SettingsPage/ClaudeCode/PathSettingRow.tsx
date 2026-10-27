import { useEffect, useState } from 'react';
import { SettingRow } from '../common';
import { useSettings } from '@/contexts/SettingsContext';
import { useBridge } from '@/hooks/useBridge';
import { SettingKey } from '@/types/settings';
import { MessageType } from '@/shared';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

interface PathSettingRowProps {
  settingKey: SettingKey.CLI_PATH | SettingKey.NODE_PATH;
  /** i18n prefix holding `label`, `description` and `placeholder`. */
  textKey: 'cli.path' | 'cli.nodePath';
  /** Asks the backend which executable it finds on its own. */
  detectType: MessageType.GET_DETECTED_CLI_PATH | MessageType.GET_DETECTED_NODE_PATH;
}

/** An executable path override; while empty, the path the backend found is shown under it. */
export function PathSettingRow({ settingKey, textKey, detectType }: PathSettingRowProps) {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { settings, updateSetting } = useSettings();
  const { send } = useBridge();
  const [detected, setDetected] = useState<string | null>(null);

  useEffect(() => {
    send<{ path?: string | null } | undefined>(detectType, {})
      .then((res) => setDetected(res?.path ?? null))
      .catch(() => setDetected(null));
  }, [send, detectType]);

  const value = settings[settingKey];

  return (
    <SettingRow
      label={t(`${textKey}.label`)}
      description={t(`${textKey}.description`)}
      isOverridden={isOverridden(settingKey)}
    >
      <div className="flex flex-col items-end gap-1">
        <input
          type="text"
          value={value || ''}
          onChange={(e) => updateSetting(settingKey, e.target.value || null)}
          placeholder={t(`${textKey}.placeholder`)}
          aria-label={t(`${textKey}.label`)}
          className="w-64 bg-surface-overlay border border-border-default rounded-lg px-3 py-1.5 text-sm text-text-primary placeholder-text-tertiary"
        />
        {detected && !value && (
          <span className="text-xs text-text-tertiary truncate max-w-64" title={detected}>
            {detected}
          </span>
        )}
      </div>
    </SettingRow>
  );
}
