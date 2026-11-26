import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { Dialog } from '@/components/Dialog';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { NATIVE_SETUP_CLOSED_EVENT, OPEN_NATIVE_SETUP_EVENT } from '@/utils/openNativeSetup';
import { NativeSetupWizard } from './NativeSetupWizard';

/**
 * The setup of the built-in agent in a dialog, for the places that are not a chat's welcome screen
 * (the first screen, the Guide). Closing it, by Done, Skip, Escape or the backdrop, marks the setup
 * closed, exactly as the welcome screen's card does: otherwise the first built-in chat would open
 * the setup again for someone who just finished or skipped it.
 */
export function NativeSetupDialog({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation('chat');
  const settings = useSettingsOrNull();
  const close = () => {
    // A save that fails says so in a toast; the dialog still closes rather than trap the user.
    void settings?.updateSettingWithScope(SettingKey.NATIVE_SETUP_CLOSED, true, 'global');
    onClose();
  };
  return (
    <Dialog label={t('setupWizard.title')} onClose={close} className="w-full max-w-md">
      <NativeSetupWizard onClose={close} className="shadow-token-lg" />
    </Dialog>
  );
}

/**
 * The one place the setup dialog opens from: mounted once in the app, it answers
 * {@link OPEN_NATIVE_SETUP_EVENT} and tells the window when the dialog has closed, so a screen
 * that offered the setup can ask again whether the agent is connected.
 */
export function NativeSetupHost() {
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const show = () => setOpen(true);
    window.addEventListener(OPEN_NATIVE_SETUP_EVENT, show);
    return () => window.removeEventListener(OPEN_NATIVE_SETUP_EVENT, show);
  }, []);
  if (!open) return null;
  return (
    <NativeSetupDialog onClose={() => {
      setOpen(false);
      window.dispatchEvent(new CustomEvent(NATIVE_SETUP_CLOSED_EVENT));
    }} />
  );
}
