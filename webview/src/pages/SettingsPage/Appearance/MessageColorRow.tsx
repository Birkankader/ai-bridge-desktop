import { useEffect, useState } from 'react';
import { SettingRow } from '../common';
import { useInheritLabel } from '../common/useInheritLabel';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';
import { MESSAGE_COLOR_PRESETS, isMessageColor } from '@/utils/messageColors';

/** Literal classes so Tailwind generates them; keyed by MESSAGE_COLOR_PRESETS. */
const SWATCH_BACKGROUND: Record<(typeof MESSAGE_COLOR_PRESETS)[number], string> = {
  '#3574F0': 'bg-[#3574F0]',
  '#6A5CFF': 'bg-[#6A5CFF]',
  '#14B8A6': 'bg-[#14B8A6]',
  '#22A06B': 'bg-[#22A06B]',
  '#E8833A': 'bg-[#E8833A]',
  '#D9468F': 'bg-[#D9468F]',
  '#E5484D': 'bg-[#E5484D]',
  '#8B8D98': 'bg-[#8B8D98]',
};

interface Props {
  settingKey: SettingKey.USER_MESSAGE_COLOR | SettingKey.MESSAGE_NAVIGATOR_COLOR;
  label: string;
  description: string;
  /** Text of the swatch that stores null — what the color falls back to for all projects. */
  defaultLabel: string;
}

/**
 * Swatches plus a hex field rather than `<input type="color">`: JCEF renders
 * off-screen, where the native color chooser does not open.
 */
export function MessageColorRow({ settingKey, label, description, defaultLabel }: Props) {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const inheritLabel = useInheritLabel();
  const { scope, settings, scopeSettings, updateSetting } = useSettings();
  const raw = scopeSettings[settingKey];
  const value = isMessageColor(raw) ? raw.toUpperCase() : null;
  const inEffect = settings[settingKey];
  const [draft, setDraft] = useState(value ?? '');

  useEffect(() => setDraft(value ?? ''), [value]);

  const save = (next: string | null) => {
    if (next !== value) updateSetting(settingKey, next);
  };
  const swatchClass = (selected: boolean) =>
    `h-5 w-5 rounded-full border border-border-default outline-offset-2 ${selected ? 'outline outline-2 outline-border-focus' : ''}`;

  return (
    <SettingRow label={label} description={description} isOverridden={isOverridden(settingKey)}>
      <div className="flex max-w-[240px] flex-wrap items-center justify-start md:justify-end gap-1.5">
        <button
          type="button"
          aria-pressed={value === null}
          onClick={() => save(null)}
          className={`rounded-full border border-border-default px-2 py-0.5 text-xs text-text-secondary hover:bg-surface-hover outline-offset-2 ${
            value === null ? 'outline outline-2 outline-border-focus' : ''
          }`}
        >
          {scope === 'project'
            ? inheritLabel(value === null, isMessageColor(inEffect) ? inEffect.toUpperCase() : defaultLabel)
            : defaultLabel}
        </button>
        {MESSAGE_COLOR_PRESETS.map(color => (
          <button
            key={color}
            type="button"
            aria-label={color}
            title={color}
            aria-pressed={value === color}
            onClick={() => save(color)}
            className={`${swatchClass(value === color)} ${SWATCH_BACKGROUND[color]}`}
          />
        ))}
        <input
          value={draft}
          onChange={(e) => setDraft(e.target.value.trim())}
          onBlur={() => {
            const next = draft.startsWith('#') ? draft : `#${draft}`;
            if (draft === '') save(null);
            else if (isMessageColor(next)) save(next.toUpperCase());
            else setDraft(value ?? '');
          }}
          placeholder="#RRGGBB"
          aria-label={t('appearance.messageColors.hexLabel', { label })}
          maxLength={7}
          spellCheck={false}
          className="w-[84px] bg-surface-overlay border border-border-control rounded-lg px-2 py-1 text-xs font-mono text-text-primary"
        />
      </div>
    </SettingRow>
  );
}
