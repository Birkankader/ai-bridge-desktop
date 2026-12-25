import { Select } from '@/components/Select';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, type SettingsState } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { SavedToggle } from './SavedToggle';
import { SettingSaveStatus } from './SettingSaveStatus';
import { useInheritLabel } from './useInheritLabel';
import { useSavedSetting } from './useSavedSetting';
import { useSaveSetting } from './useSaveSetting';

type SwitchKey = { [K in keyof SettingsState]-?: SettingsState[K] extends boolean ? K : never }[keyof SettingsState];

interface ScopedSwitchProps<K> {
  settingKey: K;
  label: string;
  disabled?: boolean;
}

/**
 * The control of an on/off setting that a project can have its own value for. For all projects it
 * is a switch. For one project it is a choice of three, because a project that says nothing of its
 * own follows the value for all projects, and a switch can neither show that nor go back to it.
 */
export function ScopedSwitch({ settingKey, label, disabled }: ScopedSwitchProps<SwitchKey>) {
  const { scope, settings, scopeSettings, resetToGlobal } = useSettings();
  const save = useSaveSetting();
  const own = scopeSettings[settingKey];
  if (scope !== 'project') {
    return (
      <SavedToggle
        value={own ?? DEFAULT_SETTINGS[settingKey]}
        onSave={(on) => save(settingKey, on)}
        label={label}
        disabled={disabled}
      />
    );
  }
  return (
    <ProjectChoice
      own={own}
      inEffect={settings[settingKey] ?? DEFAULT_SETTINGS[settingKey]}
      onSave={(on) => (on === undefined ? resetToGlobal(settingKey, { throwOnError: true }) : save(settingKey, on))}
      label={label}
      disabled={disabled}
    />
  );
}

/** The same for a switch of Claude Code's own settings file. Claude Code has these on while no file names them. */
export function ScopedClaudeSwitch({ settingKey, label }: ScopedSwitchProps<'fileCheckpointingEnabled' | 'respectGitignore'>) {
  const { scope, settings, scopeSettings, updateSetting } = useClaudeSettings();
  const own = scopeSettings[settingKey];
  return scope === 'project'
    ? <ProjectChoice own={own} inEffect={settings[settingKey] ?? true} label={label}
      onSave={(on) => updateSetting<string>(settingKey, on ?? null)} />
    : <SavedToggle value={own ?? true} label={label} onSave={(on) => updateSetting(settingKey, on)} />;
}

function ProjectChoice({ own, inEffect, onSave, label, disabled = false }: {
  /** What the project says itself; undefined while it follows all projects. */
  own: boolean | undefined;
  inEffect: boolean;
  /** Saves for the project; undefined takes its own value away. */
  onSave: (value: boolean | undefined) => Promise<void>;
  label: string;
  disabled?: boolean;
}) {
  const { t } = useTranslation('settings');
  const inheritLabel = useInheritLabel();
  const saved = useSavedSetting(own === undefined ? 'inherit' : own ? 'on' : 'off', (next) => (
    onSave(next === 'inherit' ? undefined : next === 'on')
  ), label);
  const inherit = inheritLabel(own === undefined, t(inEffect ? 'scope.on' : 'scope.off'));

  return (
    <>
      <Select
        value={saved.value}
        ariaLabel={label}
        disabled={disabled || saved.state === 'saving'}
        onChange={saved.change}
        options={[
          { value: 'inherit', label: inherit },
          { value: 'on', label: t('scope.on') },
          { value: 'off', label: t('scope.off') },
        ]}
      />
      <SettingSaveStatus state={saved.state} label={label} onRetry={saved.flush} />
    </>
  );
}
