import { ReactNode } from 'react';
import { Dialog } from '@/components/Dialog';
import { useTranslation } from '@/i18n';
import { useCloseSettings } from './useCloseSettings';
import { isMobile } from '@/config/environment';

interface SettingsOverlayProps {
  children: ReactNode;
}

export function SettingsOverlay({ children }: SettingsOverlayProps) {
  const close = useCloseSettings();
  const { t } = useTranslation('settings');

  return (
    <Dialog label={t('layout.title')} onClose={close}
      className={`w-full max-w-5xl bg-surface-base border border-border-default rounded-xl shadow-2xl overflow-hidden flex flex-col ${isMobile() ? 'h-full' : 'h-[85vh]'}`}>
          {children}
    </Dialog>
  );
}
