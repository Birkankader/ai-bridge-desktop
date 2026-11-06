import { useId, type ReactNode } from 'react';
import { useTranslation } from '@/i18n';
import { IDENTITY_COLORS, IDENTITY_ICONS, type IdentityColor, type IdentityIcon } from '@/shared';
import { IdentityMark } from './IdentityMark';
import {
  IDENTITY_ICON_COMPONENTS,
  IDENTITY_SWATCH_CLASS,
  agentLook,
  defaultAgentLook,
  defaultTeamLook,
  teamLook,
} from './identityLook';

export interface Appearance {
  color: IdentityColor | null;
  icon: IdentityIcon | null;
}

interface Props {
  kind: 'agent' | 'team';
  /** What the default is worked out from: an agent's name, a team's id. */
  defaultKey: string;
  value: Appearance;
  onChange: (next: Appearance) => void;
  disabled?: boolean;
  /** A refusal about the colour or the icon, shown under the row. */
  error?: string;
}

const ring = 'peer-checked:ring-2 peer-checked:ring-border-focus peer-checked:ring-offset-1 peer-checked:ring-offset-surface-raised peer-focus-visible:outline peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-border-focus peer-disabled:opacity-50';

/** One choice: a native radio (arrows move through the group, in either direction) under a drawing. */
function Choice({ group, checked, onPick, label, disabled, children }: {
  group: string;
  checked: boolean;
  onPick: () => void;
  label: string;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <label title={label} className={`relative inline-flex ${disabled ? '' : 'cursor-pointer'}`}>
      <input type="radio" name={group} checked={checked} onChange={onPick} disabled={disabled} className="peer sr-only" />
      {children}
      <span className="sr-only">{label}</span>
    </label>
  );
}

/**
 * The Appearance row of the agent and team editors: a colour and an icon, each with Default, which
 * leaves the choice to the name (an agent) or the id (a team). The mark beside it shows the result.
 * Looks grant nothing and are never a reason to refuse a file.
 */
export function AppearancePicker({ kind, defaultKey, value, onChange, disabled, error }: Props) {
  const { t } = useTranslation('teams');
  const colorGroup = useId();
  const iconGroup = useId();
  const fallback = kind === 'agent' ? defaultAgentLook(defaultKey || '-') : defaultTeamLook(defaultKey);
  const shown = kind === 'agent' ? agentLook(defaultKey || '-', value.color, value.icon) : teamLook(defaultKey, value.color, value.icon);
  const DefaultIcon = IDENTITY_ICON_COMPONENTS[fallback.icon];
  const pill = `inline-flex h-8 items-center gap-1.5 rounded-full border border-dashed border-border-strong px-2.5 text-xs text-text-primary ${ring}`;

  return (
    <fieldset data-appearance className="m-0 min-w-0 border-0 p-0">
      <legend className="block text-xs font-medium text-text-secondary">{t('identity.appearance')}</legend>
      <div className="mt-1 flex items-center gap-2">
        <IdentityMark look={shown} size="md" />
        <p className="m-0 min-w-0 flex-1 text-xs text-text-secondary">{t(kind === 'agent' ? 'identity.hintAgent' : 'identity.hintTeam')}</p>
      </div>

      <div role="radiogroup" aria-label={t('identity.color')} className="mt-2 flex flex-wrap items-center gap-2">
        <Choice group={colorGroup} checked={value.color === null} onPick={() => onChange({ ...value, color: null })} label={t('identity.defaultColor', { color: t(`identity.colors.${fallback.color}`) })} disabled={disabled}>
          <span aria-hidden="true" className={pill}>
            <span className={`h-3.5 w-3.5 rounded-full ${IDENTITY_SWATCH_CLASS[fallback.color]}`} />
            {t('identity.default')}
          </span>
        </Choice>
        {IDENTITY_COLORS.map(color => (
          <Choice key={color} group={colorGroup} checked={value.color === color} onPick={() => onChange({ ...value, color })} label={t(`identity.colors.${color}`)} disabled={disabled}>
            <span aria-hidden="true" data-swatch={color} className={`h-6 w-6 rounded-full ${IDENTITY_SWATCH_CLASS[color]} ${ring}`} />
          </Choice>
        ))}
      </div>

      <div role="radiogroup" aria-label={t('identity.icon')} className="mt-2 flex flex-wrap items-center gap-1.5">
        <Choice group={iconGroup} checked={value.icon === null} onPick={() => onChange({ ...value, icon: null })} label={t('identity.defaultIcon', { icon: t(`identity.icons.${fallback.icon}`) })} disabled={disabled}>
          <span aria-hidden="true" className={pill}>
            <DefaultIcon className="h-4 w-4" aria-hidden="true" />
            {t('identity.default')}
          </span>
        </Choice>
        {IDENTITY_ICONS.map(icon => {
          const Icon = IDENTITY_ICON_COMPONENTS[icon];
          return (
            <Choice key={icon} group={iconGroup} checked={value.icon === icon} onPick={() => onChange({ ...value, icon })} label={t(`identity.icons.${icon}`)} disabled={disabled}>
              <span aria-hidden="true" data-icon-choice={icon} className={`grid h-8 w-8 place-items-center rounded-md border border-border-default text-text-primary hover:bg-surface-hover ${ring}`}>
                <Icon className="h-[18px] w-[18px]" aria-hidden="true" />
              </span>
            </Choice>
          );
        })}
      </div>
      {error && <p role="status" data-field-error="appearance" className="m-0 mt-1.5 text-sm text-state-error-fg">{error}</p>}
    </fieldset>
  );
}
