import { useEffect, useState } from 'react';
import { SettingRow } from '../common';
import { Select, type SelectOption } from '@/components/Select';
import { useSettings } from '@/contexts/SettingsContext';
import { useBridge } from '@/hooks/useBridge';
import { SettingKey } from '@/types/settings';
import { MessageType } from '@/shared';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

interface TerminalInfo {
  id: string;
  name: string;
  path: string;
  isDefault: boolean;
}

const CUSTOM_MARKER = '__custom__';

function toSelectValue(app: string | null, terminals: TerminalInfo[]): string {
  if (app === null) return '';
  if (terminals.some((t) => t.name === app)) return app;
  return CUSTOM_MARKER;
}

/** The terminal "Open Claude in Terminal" uses. */
export function TerminalAppRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { settings, updateSetting, scope } = useSettings();
  const { send } = useBridge();
  const [terminals, setTerminals] = useState<TerminalInfo[]>([]);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    send<{ terminals?: TerminalInfo[] } | undefined>(MessageType.GET_AVAILABLE_TERMINALS, {})
      .then((res) => setTerminals(res?.terminals ?? []))
      .catch(() => {})
      .finally(() => setLoading(false));
  }, [send]);

  // The program to start is the global file's alone: the project tab shows it, read-only.
  const readOnly = scope === 'project';
  const terminalApp = settings[SettingKey.TERMINAL_APP];
  const selectValue = toSelectValue(terminalApp, terminals);
  const [customInput, setCustomInput] = useState(selectValue === CUSTOM_MARKER ? (terminalApp ?? '') : '');

  const options: SelectOption[] = [
    { value: '', label: t('cli.terminal.app.systemDefault') },
    ...terminals.map((terminal) => ({
      value: terminal.name,
      label: terminal.isDefault ? t('cli.terminal.app.defaultSuffix', { label: terminal.name }) : terminal.name,
    })),
    { value: CUSTOM_MARKER, label: t('cli.terminal.app.custom') },
  ];

  return (
    <SettingRow
      label={t('cli.terminal.app.label')}
      description={t('cli.terminal.app.description')}
      isOverridden={isOverridden(SettingKey.TERMINAL_APP)}
      globalOnlyNote={readOnly}
    >
      {loading ? (
        <span className="text-sm text-text-tertiary">{t('cli.terminal.app.detecting')}</span>
      ) : (
        <div className="flex items-center gap-2">
          <Select
            value={selectValue}
            options={options}
            ariaLabel={t('cli.terminal.app.label')}
            disabled={readOnly}
            onChange={(value) => {
              if (readOnly) return;
              void updateSetting(SettingKey.TERMINAL_APP, (value === CUSTOM_MARKER ? customInput : value) || null);
            }}
            className="bg-surface-overlay border border-border-default rounded-lg px-3 py-1.5 text-sm text-text-primary"
          />
          {selectValue === CUSTOM_MARKER && (
            <input
              type="text"
              value={customInput}
              readOnly={readOnly}
              onChange={(e) => {
                if (readOnly) return;
                setCustomInput(e.target.value);
                void updateSetting(SettingKey.TERMINAL_APP, e.target.value || null);
              }}
              placeholder={t('cli.terminal.app.customPlaceholder')}
              aria-label={t('cli.terminal.app.custom')}
              className={`w-40 bg-surface-overlay border border-border-default rounded-lg px-3 py-1.5 text-sm text-text-primary placeholder-text-tertiary ${readOnly ? 'cursor-not-allowed opacity-70' : ''}`}
            />
          )}
        </div>
      )}
    </SettingRow>
  );
}
