import { useEffect, useState } from 'react';
import { SettingRow } from '../common';
import { useSettings } from '@/contexts/SettingsContext';
import { useBridge } from '@/hooks/useBridge';
import { SettingKey } from '@/types/settings';
import { MessageType } from '@/shared';
import { useTranslation } from '@/i18n';
import { isGlobalOnlySetting, useIsOverriddenByProject } from '@/utils/settingsScope';

interface PathSettingRowProps {
  settingKey: SettingKey.CLI_PATH;
  /** i18n prefix holding `label`, `description` and `placeholder`. */
  textKey: 'cli.path';
  /** Asks the backend which executable it finds on its own. */
  detectType: MessageType.GET_DETECTED_CLI_PATH;
}

/** An executable path override; while empty, the path the backend found is shown under it. */
export function PathSettingRow({ settingKey, textKey, detectType }: PathSettingRowProps) {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { settings, updateSetting, scope } = useSettings();
  const { send } = useBridge();
  const [detected, setDetected] = useState<string | null>(null);

  useEffect(() => {
    send<{ path?: string | null } | undefined>(detectType, {})
      .then((res) => setDetected(res?.path ?? null))
      .catch(() => setDetected(null));
  }, [send, detectType]);

  const value = settings[settingKey];
  // A path to a program (the CLI) is the global file's alone: the project tab shows it, read-only.
  const readOnly = isGlobalOnlySetting(settingKey) && scope === 'project';

  return (
    <SettingRow
      label={t(`${textKey}.label`)}
      description={t(`${textKey}.description`)}
      isOverridden={isOverridden(settingKey)}
      globalOnlyNote={readOnly}
      stacked
    >
      <div className="flex w-full flex-col items-stretch gap-1">
        <input
          type="text"
          value={value || ''}
          readOnly={readOnly}
          onChange={(e) => { if (!readOnly) void updateSetting(settingKey, e.target.value || null); }}
          placeholder={t(`${textKey}.placeholder`)}
          aria-label={t(`${textKey}.label`)}
          className={`w-full bg-surface-overlay border border-border-default rounded-lg px-3 py-1.5 text-sm text-text-primary placeholder-text-tertiary ${readOnly ? 'cursor-not-allowed opacity-70' : ''}`}
        />
        {detected && !value && (
          <span className="text-xs text-text-tertiary break-all" title={detected}>
            {detected}
          </span>
        )}
      </div>
    </SettingRow>
  );
}
