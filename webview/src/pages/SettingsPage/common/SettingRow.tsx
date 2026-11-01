import type { ReactNode } from 'react';
import { SettingDescription } from './SettingDescription';
import { GlobalOnlyNote } from './GlobalOnlyNote';
import { SettingBadge, SettingBadgeVariant } from '@/components';
import { useTranslation } from '@/i18n';

interface SettingRowProps {
  label: string;
  /**
   * ReactNode rather than string so a row can end its description with an
   * inline affordance such as a link. Plain strings still work unchanged.
   */
  description?: ReactNode;
  /** Optional badge(s) shown to the right of the label (e.g. native / project). */
  badge?: ReactNode;
  /**
   * The project sets this key too, so the global value on screen is not the one
   * in effect. The row then says so and stops accepting edits, because a global
   * change the project overrides looks applied and is not (issue #344).
   *
   * Passed in rather than looked up here: this stays a presentational component,
   * and the sections handing it down already hold the settings context.
   * {@link useIsOverriddenByProject} computes it.
   */
  isOverridden?: boolean;
  /**
   * Say that this setting exists in the global scope only, under the row. A setting
   * that names a program to run does (see GLOBAL_ONLY_SETTING_KEYS): on the
   * project tab the row stays and shows the global value, read-only, and this is
   * the note that tells why, with a button to the tab where it can be changed.
   * The row passes it while the project tab is the one open, and makes its own
   * controls read-only in the same breath.
   */
  globalOnlyNote?: boolean;
  /**
   * Put the control on its own full-width line below the label. For values that
   * are read as text — URLs, model ids, paths, secret names — where a few
   * characters beside the label force scrolling or a clipped value.
   */
  stacked?: boolean;
  children: ReactNode;
}

export function SettingRow(props: SettingRowProps) {
  const { label, description, badge, isOverridden, globalOnlyNote, stacked = false, children } = props;
  const { t } = useTranslation('settings');

  // Label on the left, control on the right; stacked rows put the control below.
  // The inline layout wraps only when the two no longer fit side by side, so a
  // narrow panel keeps a toggle or a short select beside its label and moves
  // just the wide controls down.
  return (
    <div className={`workbench-setting-row flex py-3 border-b border-border-default ${stacked
      ? 'flex-col items-stretch gap-2'
      : 'flex-wrap items-center justify-between'}`}>
      <div className={stacked ? 'min-w-0' : 'flex-1 basis-48'}>
        <div className="flex items-center gap-1.5">
          <label className="text-sm text-text-primary">{label}</label>
          {badge}
          {isOverridden && <SettingBadge variant={SettingBadgeVariant.ProjectOverride} />}
        </div>
        {description && <SettingDescription>{description}</SettingDescription>}
        {globalOnlyNote && <GlobalOnlyNote />}
      </div>
      <div className={`workbench-setting-control flex-shrink-0 ${stacked ? 'w-full' : ''}`}>
        {isOverridden ? (
          // Dimmed and inert rather than hidden: the setting still exists and the
          // user should see what it is set to globally, just not be able to edit a
          // value the project would keep overriding. `title` carries the reason to
          // pointer users; the badge beside the label carries it to everyone else.
          <div className="cursor-not-allowed" title={t('badges.projectOverride')}>
            <div className="opacity-40 pointer-events-none select-none" aria-disabled>
              {children}
            </div>
          </div>
        ) : (
          children
        )}
      </div>
    </div>
  );
}
