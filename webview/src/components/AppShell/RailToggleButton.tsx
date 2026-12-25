import { useTranslation } from '@/i18n';
import { useAppShellOrNull } from './AppShellContext';
import { useShortcutsVersion } from '@/shortcuts/registry';
import { toggleRailShortcutLabel } from './railState';

/**
 * Shows or hides the session rail. Drawn in two places that never show at once:
 * at the head of the rail, and at the start of the header while the rail is
 * away, so the way back is always where the eye already is. `text` draws a word
 * beside the icon and names the button.
 */
export function RailToggleButton({ className = '', text }: { className?: string; text?: string }) {
  const { t } = useTranslation('shell');
  const shell = useAppShellOrNull();
  useShortcutsVersion();
  if (!shell) return null;

  const label = shell.railVisible ? t('rail.hide') : t('rail.show');
  return (
    <button
      type="button"
      onClick={shell.toggleRail}
      aria-label={text ?? label}
      aria-expanded={shell.railVisible}
      aria-controls={shell.railId}
      title={`${label} (${toggleRailShortcutLabel()})`}
      className={`${text ? 'flex items-center gap-2 px-2 text-label font-medium' : 'grid w-8 place-items-center'} h-8 shrink-0 rounded-lg text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus ${className}`}
    >
      <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden="true" className="rtl:-scale-x-100">
        <rect x="2" y="2.5" width="12" height="11" rx="2" />
        <path d="M6 2.5v11" />
      </svg>
      {text}
    </button>
  );
}
