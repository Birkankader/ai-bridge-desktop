import { useEffect, useRef, useState } from 'react';
import { BuildingOffice2Icon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { Dialog, topLayerDepth } from '@/components/Dialog';
import { useTranslation } from '@/i18n';
import { useLowResourceMode } from '@/pages/ChatPage/performance/useLowResourceMode';
import { Route } from '@/router/routes';
import { openOffice } from '@/utils/openOffice';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { useOffice } from './useOffice';

/** How long to wait while another dialog has the keyboard. */
const RETRY_MS = 5000;
/** How long after the office is known its page is made ready, so it opens without loading first. */
const READY_PAGE_MS = 4000;

/**
 * Tells the user once that the office is on and what it sends: shown at the first start that has
 * an office server to talk to, until any of its buttons is pressed. The core keeps that answer
 * (`informedAt` in `office.json`), so every window closes it together and it never comes back.
 */
export function OfficeNoticeHost() {
  const { view, update } = useOffice();
  const [ready, setReady] = useState(false);
  const [closed, setClosed] = useState(false);
  const lowResource = useLowResourceMode();
  const on = view?.enabled === true && view.url !== '' && !lowResource;
  useEffect(() => {
    if (!on) return undefined;
    const timer = window.setTimeout(() => { void import('./OfficePage').catch(() => undefined); }, READY_PAGE_MS);
    return () => window.clearTimeout(timer);
  }, [on]);
  const due = !closed && view !== null && view.enabled && !view.informed && view.url !== '';

  useEffect(() => {
    if (!due || ready) return undefined;
    let timer = 0;
    const tryShow = () => {
      // Another dialog has the keyboard: wait for it to close.
      if (topLayerDepth() > 0) {
        timer = window.setTimeout(tryShow, RETRY_MS);
        return;
      }
      setReady(true);
    };
    timer = window.setTimeout(tryShow, 1500);
    return () => window.clearTimeout(timer);
  }, [due, ready]);

  if (!due || !ready) return null;
  const close = (then?: () => void) => {
    setClosed(true);
    void update({ informed: true }).catch(() => undefined);
    then?.();
  };
  return <OfficeNotice onClose={close} />;
}

function OfficeNotice({ onClose }: { onClose: (then?: () => void) => void }) {
  const { t } = useTranslation('office');
  const ok = useRef<HTMLButtonElement>(null);
  return (
    <Dialog label={t('notice.title')} onClose={() => onClose()} initialFocus={ok}
      className="flex w-full max-w-md flex-col overflow-hidden rounded-[14px] border border-border-default bg-surface-raised shadow-lg">
      <header className="flex items-start gap-3 px-5 pb-2 pt-5">
        <span aria-hidden="true" className="grid h-9 w-9 shrink-0 place-items-center rounded-full bg-accent-primary-subtle text-accent-primary-hover">
          <BuildingOffice2Icon className="h-5 w-5" />
        </span>
        <h2 className="min-w-0 flex-1 pt-1.5 text-base font-semibold leading-snug text-text-primary">{t('notice.title')}</h2>
      </header>
      <p className="m-0 px-5 pb-4 text-sm leading-relaxed text-text-secondary">{t('notice.body')}</p>
      <footer className="flex flex-wrap justify-end gap-2 border-t border-border-subtle px-5 py-3">
        <Button variant="quiet" size="lg" onClick={() => onClose(() => void openSettingsAt(Route.SETTINGS_INTEGRATIONS, { settingId: 'office' }))}>
          {t('notice.settings')}
        </Button>
        <Button variant="line" size="lg" onClick={() => onClose(openOffice)}>
          {t('notice.open')}
        </Button>
        <Button variant="primary" size="lg" ref={ok} onClick={() => onClose()}>
          {t('notice.ok')}
        </Button>
      </footer>
    </Dialog>
  );
}
