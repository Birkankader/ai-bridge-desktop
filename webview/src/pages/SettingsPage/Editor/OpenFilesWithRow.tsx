import { useState, useEffect } from 'react';
import { SettingRow } from '../common';
import { Select, type SelectOption } from '@/components/Select';
import { useSettings } from '@/contexts/SettingsContext';
import { useBridge } from '@/hooks/useBridge';
import { SettingKey, OPEN_FILES_WITH_CUSTOM_VALUE } from '@/types/settings';
import { MessageType } from '@/shared';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** A detected editor as returned by GET_AVAILABLE_EDITORS. */
interface EditorInfo {
  id: string;
  name: string;
  path: string;
}

const CUSTOM_MARKER = OPEN_FILES_WITH_CUSTOM_VALUE;
const TARGET_PATH = '%TARGET_PATH%';

/**
 * "Open files with" — which program opens a file reference clicked in chat.
 *
 * The user picks a detected editor, a custom program (executable path + argument
 * template), or the OS default (empty).
 */
export function OpenFilesWithRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { settings, updateSetting, scope } = useSettings();
  const { send } = useBridge();

  // The program to start is the global file's alone: the project tab shows it, read-only.
  const readOnly = scope === 'project';

  const [editors, setEditors] = useState<EditorInfo[]>([]);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    send<{ editors?: EditorInfo[] } | undefined>(MessageType.GET_AVAILABLE_EDITORS, {})
      .then((res) => {
        setEditors(res?.editors ?? []);
        setLoading(false);
      })
      .catch(() => setLoading(false));
  }, [send]);

  const openFilesWith = settings[SettingKey.OPEN_FILES_WITH];
  const custom = settings[SettingKey.OPEN_FILES_WITH_CUSTOM];
  const isCustom = openFilesWith === CUSTOM_MARKER;
  const selectValue = isCustom ? CUSTOM_MARKER : openFilesWith ?? '';

  const options: SelectOption[] = [
    { value: '', label: t('cli.openFilesWith.systemDefault') },
    ...editors.map((e) => ({ value: e.name, label: e.name })),
    { value: CUSTOM_MARKER, label: t('cli.openFilesWith.configureCustom') },
  ];

  const handleSelectChange = (value: string) => {
    if (readOnly) return;
    // A single write per change: the custom details (path/arguments) are saved
    // separately when the user edits them below. Writing OPEN_FILES_WITH and
    // OPEN_FILES_WITH_CUSTOM back-to-back here raced the settings-file write.
    if (value === CUSTOM_MARKER) {
      void updateSetting(SettingKey.OPEN_FILES_WITH, CUSTOM_MARKER);
    } else {
      void updateSetting(SettingKey.OPEN_FILES_WITH, value || null);
    }
  };

  const updateCustom = (patch: Partial<{ path: string; arguments: string }>) => {
    if (readOnly) return;
    void updateSetting(SettingKey.OPEN_FILES_WITH_CUSTOM, {
      path: patch.path ?? custom?.path ?? '',
      arguments: patch.arguments ?? custom?.arguments ?? TARGET_PATH,
    });
  };

  const handleChoose = async () => {
    const res = await send<{ paths?: string[] } | undefined>(MessageType.PICK_FILES, { mode: 'files', multiple: false }, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
    const picked = res?.paths?.[0];
    if (picked) {
      updateCustom({ path: picked });
    }
  };

  const inputClass =
    `bg-surface-overlay border border-border-default rounded-lg px-3 py-1.5 text-sm text-text-primary placeholder-text-tertiary ${readOnly ? 'cursor-not-allowed opacity-70' : ''}`;

  return (
    <SettingRow
      label={t('cli.openFilesWith.label')}
      description={t('cli.openFilesWith.description')}
      isOverridden={isOverridden(SettingKey.OPEN_FILES_WITH)}
      globalOnlyNote={readOnly}
    >
      {loading ? (
        <span className="text-sm text-text-tertiary">{t('cli.openFilesWith.detecting')}</span>
      ) : (
        <div className="flex flex-col items-end gap-2">
          <Select
            value={selectValue}
            options={options}
            ariaLabel={t('cli.openFilesWith.label')}
            disabled={readOnly}
            onChange={handleSelectChange}
            className="bg-surface-overlay border border-border-default rounded-lg px-3 py-1.5 text-sm text-text-primary"
          />
          {isCustom && (
            <div className="flex w-72 flex-col gap-2">
              <div className="flex items-center gap-2">
                <input
                  type="text"
                  value={custom?.path ?? ''}
                  readOnly={readOnly}
                  onChange={(e) => updateCustom({ path: e.target.value })}
                  placeholder={t('cli.openFilesWith.pathPlaceholder')}
                  className={`flex-1 ${inputClass}`}
                />
                <button
                  type="button"
                  onClick={handleChoose}
                  disabled={readOnly}
                  className="shrink-0 rounded-lg border border-border-default bg-surface-overlay px-3 py-1.5 text-sm text-text-primary hover:bg-surface-hover disabled:cursor-not-allowed disabled:opacity-50 disabled:hover:bg-surface-overlay"
                >
                  {t('cli.openFilesWith.choose')}
                </button>
              </div>
              <input
                type="text"
                value={custom?.arguments ?? TARGET_PATH}
                readOnly={readOnly}
                onChange={(e) => updateCustom({ arguments: e.target.value })}
                placeholder={TARGET_PATH}
                className={inputClass}
              />
            </div>
          )}
        </div>
      )}
    </SettingRow>
  );
}
