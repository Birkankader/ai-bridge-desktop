import { useCallback } from 'react';
import { getAdapter } from '@/adapters';
import { useTranslation } from '@/i18n';
import { useWindowChrome } from '@/hooks/useWindowChrome';

/**
 * The window's own buttons, drawn by the app because a frameless window has no
 * OS title bar to draw them (Windows only; `useWindowChrome` says which). They
 * sit at the inline end of the whole window and follow its direction, as Windows
 * mirrors its caption buttons: minimize, maximize, close in left-to-right, and
 * the mirror image in right-to-left, where close is at the far left. They are
 * 46px wide and the full height of the bar, like the OS buttons.
 *
 * Every window route draws this one component; there is no second set of
 * window controls anywhere.
 */
export function WindowControls({ className = '' }: { className?: string }) {
  const { t } = useTranslation('shell');
  const chrome = useWindowChrome();
  const minimize = useCallback(() => { getAdapter().windowMinimize().catch(() => {}); }, []);
  const toggleMaximize = useCallback(() => { getAdapter().windowToggleMaximize().catch(() => {}); }, []);
  const close = useCallback(() => { getAdapter().windowClose().catch(() => {}); }, []);

  if (!chrome || chrome.decorated) return null;

  const buttonClass = 'grid h-full w-[46px] place-items-center text-text-primary transition-colors hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus';
  const iconClass = 'h-[10px] w-[10px]';

  return (
    <div data-window-controls className={`flex h-full shrink-0 items-stretch ${className}`}>
      <button type="button" onClick={minimize} aria-label={t('window.minimize')} title={t('window.minimize')} className={buttonClass}>
        <svg aria-hidden="true" viewBox="0 0 10 10" className={iconClass}><path d="M0 5h10" stroke="currentColor" strokeWidth="1" /></svg>
      </button>
      <button
        type="button"
        onClick={toggleMaximize}
        aria-label={chrome.maximized ? t('window.restore') : t('window.maximize')}
        title={chrome.maximized ? t('window.restore') : t('window.maximize')}
        className={buttonClass}
      >
        {chrome.maximized
          ? <svg aria-hidden="true" viewBox="0 0 10 10" className={iconClass} fill="none" stroke="currentColor" strokeWidth="1"><rect x="0.5" y="2.5" width="7" height="7" /><path d="M2.5 2.5v-2h7v7h-2" /></svg>
          : <svg aria-hidden="true" viewBox="0 0 10 10" className={iconClass} fill="none" stroke="currentColor" strokeWidth="1"><rect x="0.5" y="0.5" width="9" height="9" /></svg>}
      </button>
      <button
        type="button"
        onClick={close}
        aria-label={t('window.close')}
        title={t('window.close')}
        className={`${buttonClass} hover:bg-state-error-fg hover:text-text-inverse`}
      >
        <svg aria-hidden="true" viewBox="0 0 10 10" className={iconClass}><path d="M0 0l10 10M10 0L0 10" stroke="currentColor" strokeWidth="1" /></svg>
      </button>
    </div>
  );
}
