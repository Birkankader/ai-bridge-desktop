import { useId } from 'react';
import { useEffort } from '@/hooks/useEffort';
import { useWorkingDir } from '@/contexts/WorkingDirContext';
import { buildEffortLevels, EFFORT_AUTO } from '@/types/effort';
import { useTranslation } from '@/i18n';
import { Select } from '@/components/Select';

/** The same effort setting as the mode/command controls, reachable beside model selection. */
export function EffortSelect() {
  const { t } = useTranslation('common');
  const id = useId();
  const { workingDirectory } = useWorkingDir();
  const { supportsEffort, levels, current, ultracodeAvailable, ultracodeEnabled, setLevel, enableUltracode, isSaving, error } = useEffort();
  return <div className="shrink-0 border-t border-border-subtle px-3 py-2">
    <div className="flex items-center justify-between gap-3">
      <label htmlFor={id} className="text-sm text-text-primary">{t('effortControl.label')}</label>
      <Select id={id} disabled={!supportsEffort || isSaving}
        value={ultracodeEnabled ? 'ultracode' : current}
        onChange={(value) => value === 'ultracode' ? enableUltracode() : setLevel(value)}
        className="min-w-0"
        options={[
          { value: EFFORT_AUTO, label: t('effortLevels.auto') },
          ...buildEffortLevels(levels).map((level) => ({ value: level.key, label: level.label })),
          ...(ultracodeAvailable ? [{ value: 'ultracode', label: t('effortLevels.ultracode') }] : []),
        ]} />
    </div>
    {isSaving && <p role="status" className="mt-1 text-xs text-text-tertiary">{t('effortControl.saving')}</p>}
    {error && <p role="alert" className="mt-1 text-xs text-state-error-fg">{error}</p>}
    <p className="mt-1 text-xs leading-relaxed text-text-tertiary">{t(!supportsEffort ? 'effortControl.unsupported' : workingDirectory ? 'effortControl.projectHint' : 'effortControl.globalHint')}</p>
  </div>;
}
