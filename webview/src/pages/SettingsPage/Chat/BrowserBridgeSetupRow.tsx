import { useEffect, useState } from 'react';
import { isRemotePage } from '@/config/environment';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { SettingRow } from '../common';

type Browser = 'chrome' | 'edge';
type Setup = { folder: string | null; browsers: Browser[] };

export function BrowserBridgeSetupRow() {
  const { t } = useTranslation('settings');
  const { send } = useBridgeContext();
  const remote = isRemotePage();
  const [setup, setSetup] = useState<Setup>();
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState<boolean>();
  const [error, setError] = useState('');

  useEffect(() => {
    if (remote) return;
    let mounted = true;
    send<Setup>(MessageType.GET_BROWSER_BRIDGE_SETUP, {}).then(
      next => { if (mounted) setSetup(next); },
      reason => { if (mounted) setError(String(reason)); },
    );
    return () => { mounted = false; };
  }, [remote, send]);

  if (remote || (!setup?.folder && !error)) return null;

  async function open(browser: Browser) {
    if (!setup?.folder || busy) return;
    setBusy(true);
    setError('');
    try {
      // Clipboard access needs the user's gesture while the desktop window still has focus.
      let wrote = false;
      try {
        if (navigator.clipboard) {
          await navigator.clipboard.writeText(setup.folder);
          wrote = true;
        }
      } catch { /* The selectable path below also works when the clipboard is unavailable. */ }
      setCopied(wrote);
      await send(MessageType.OPEN_BROWSER_BRIDGE_SETUP, { browser });
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(false);
    }
  }

  return <SettingRow label={t('browserBridge.label')} description={<>
    {t(setup?.browsers.length === 0 ? 'browserBridge.noBrowser' : 'browserBridge.description')}
    {copied !== undefined && <span role="status" className="mt-1 block">
      {t(copied ? 'browserBridge.copied' : 'browserBridge.usePath')}
      <code className="mt-1 block select-all break-all">{setup?.folder}</code>
    </span>}
    {error && <span role="alert" className="mt-1 block text-status-error">{error}</span>}
  </>}>
    <div className="flex gap-2">
      {setup?.browsers.map(browser => <button key={browser} type="button" disabled={busy}
        className="rounded-md border border-border-default px-3 py-2 text-sm hover:bg-surface-overlay disabled:opacity-50"
        onClick={() => void open(browser)}>{t(`browserBridge.${browser}`)}</button>)}
    </div>
  </SettingRow>;
}
