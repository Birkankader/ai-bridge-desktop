import { useCallback, useEffect, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { ConversationDialog } from '@/components/ConversationTools/ConversationDialog';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';

interface RemoteAddress {
  address: string;
  kind: 'loopback' | 'private' | 'network';
}

interface RemoteDevice {
  id: string;
  name: string;
  createdAt: number;
  lastUsedAt: number | null;
  /** It sees names and states, and not what is in the files. */
  contentHidden: boolean;
}

/** GET_REMOTE_ACCESS. The code is not here: it comes once, in the answer that created it. */
interface RemoteAccess {
  enabled: boolean;
  address: string;
  port: number;
  hostName: string | null;
  listening: string | null;
  addresses: RemoteAddress[];
  devices: RemoteDevice[];
  pairingExpiresAt: number | null;
  notice: string | null;
}

const OTHER = 'other';
const INPUT = 'rounded-md border border-border-control bg-surface-base px-2 py-1.5 text-sm';

const isLoopback = (address: string) => address === '127.0.0.1' || address === '::1';

/** Turn it on and off, choose where it listens, pair a device, and take a device away. */
export function RemoteAccessDialog({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation('settings');
  const { send, subscribe } = useBridgeContext();
  const { confirm, confirmDialog } = useConfirmDialog();
  const [view, setView] = useState<RemoteAccess | null>(null);
  const [error, setError] = useState('');
  const [otherChosen, setOtherChosen] = useState(false);
  const [address, setAddress] = useState('');
  const [port, setPort] = useState('');
  const [hostName, setHostName] = useState('');
  const [code, setCode] = useState<{ code: string; expiresAt: number } | null>(null);
  // On until the user turns it off: what a device may read is given away, never left open.
  const [contentHidden, setContentHidden] = useState(true);
  const [now, setNow] = useState(() => Date.now());

  const show = useCallback((next: RemoteAccess) => {
    setView(next);
    setAddress(next.address);
    setPort(String(next.port));
    setHostName(next.hostName ?? '');
  }, []);

  const load = useCallback(async () => {
    try {
      show(await send<RemoteAccess>(MessageType.GET_REMOTE_ACCESS, {}));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  }, [send, show]);

  useEffect(() => {
    void load();
    return subscribe(MessageType.REMOTE_ACCESS_CHANGED, () => {
      void load();
    });
  }, [load, subscribe]);

  useEffect(() => {
    if (!code) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [code]);

  const update = async (changes: Partial<Pick<RemoteAccess, 'enabled' | 'address' | 'port' | 'hostName'>>) => {
    setError('');
    try {
      show(await send<RemoteAccess>(MessageType.UPDATE_REMOTE_ACCESS, changes));
      setCode(null);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
      void load();
    }
  };

  /** Off the computer's own address, the user says so a second time, having read what it means. */
  const confirmedNetwork = async (target: string) =>
    isLoopback(target) ||
    confirm({
      title: t('remote.confirmNetworkTitle', { address: target }),
      message: t('remote.confirmNetworkBody', { address: target }),
      confirmLabel: t('remote.confirmNetwork'),
      variant: 'danger',
    });

  const toggle = async (enabled: boolean) => {
    if (enabled && view && !(await confirmedNetwork(view.address))) return;
    await update({ enabled });
  };

  const chooseAddress = async (target: string) => {
    if (target === view?.address) return;
    if (!(await confirmedNetwork(target))) {
      setAddress(view?.address ?? '');
      return;
    }
    await update({ address: target });
  };

  const createCode = async () => {
    setError('');
    try {
      const answer = await send<{ code: string; expiresAt: number }>(MessageType.CREATE_REMOTE_PAIRING_CODE, { contentHidden });
      setNow(Date.now());
      setCode(answer);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  };

  const removeDevice = async (device: RemoteDevice) => {
    const confirmed = await confirm({
      title: t('remote.removeTitle'),
      message: t('remote.removeBody', { name: device.name }),
      confirmLabel: t('remote.remove'),
      variant: 'danger',
    });
    if (!confirmed) return;
    try {
      show(await send<RemoteAccess>(MessageType.DELETE_REMOTE_DEVICE, { id: device.id }));
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
    }
  };

  const offered = view?.addresses ?? [];
  const isOther = otherChosen || (view !== null && !offered.some((item) => item.address === view.address));
  const secondsLeft = code ? Math.max(0, Math.ceil((code.expiresAt - now) / 1000)) : 0;
  const shownUrl = view?.listening ? `http://${view.hostName || view.listening}` : '';

  return (
    <ConversationDialog title={t('remote.title')} onClose={onClose}>
      <div className="flex flex-col gap-4 overflow-y-auto p-4 text-sm">
        <div role="note" className="flex flex-col gap-1 rounded-md border border-state-warning-border p-3">
          <p className="font-medium">{t('remote.warningTitle')}</p>
          <p>{t('remote.warningAgent')}</p>
          <p>{t('remote.warningPlain')}</p>
          <p>{t('remote.warningNetwork')}</p>
        </div>

        {error && <p role="alert" className="text-state-error-fg">{error}</p>}
        {view?.notice && <p role="alert" className="text-state-error-fg">{view.notice}</p>}

        {view && (
          <>
            <label className="flex items-center gap-2">
              <ToggleSwitch checked={view.enabled} onChange={(enabled) => void toggle(enabled)} />
              {t('remote.enabled')}
            </label>

            <div className="grid gap-3 sm:grid-cols-2">
              <label className="flex flex-col gap-1">
                {t('remote.address')}
                <Select
                  ariaLabel={t('remote.address')}
                  value={isOther ? OTHER : view.address}
                  onChange={(target) => {
                    setOtherChosen(target === OTHER);
                    if (target !== OTHER) void chooseAddress(target);
                  }}
                  options={[
                    ...offered.map((item) => ({ value: item.address, label: `${item.address} (${t(`remote.addressKind.${item.kind}`)})` })),
                    { value: OTHER, label: t('remote.addressOther') },
                  ]}
                />
                {isOther && (
                  <input
                    className={INPUT}
                    value={address}
                    aria-label={t('remote.addressOther')}
                    placeholder="100.64.0.1"
                    onChange={(event) => setAddress(event.target.value)}
                    onBlur={() => void chooseAddress(address.trim())}
                  />
                )}
              </label>
              <label className="flex flex-col gap-1">
                {t('remote.port')}
                <input
                  className={INPUT}
                  inputMode="numeric"
                  value={port}
                  onChange={(event) => setPort(event.target.value)}
                  onBlur={() => {
                    // An emptied field keeps the port: a paired device reaches this computer at it.
                    if (port.trim() === '') {
                      setPort(String(view.port));
                      return;
                    }
                    const next = Number(port);
                    if (next !== view.port) void update({ port: next });
                  }}
                />
              </label>
            </div>

            <label className="flex flex-col gap-1">
              {t('remote.hostName')}
              <input
                className={INPUT}
                value={hostName}
                placeholder="my-computer.tailnet.ts.net"
                onChange={(event) => setHostName(event.target.value)}
                onBlur={() => {
                  if (hostName.trim() !== (view.hostName ?? '')) void update({ hostName: hostName.trim() });
                }}
              />
              <span className="text-xs text-text-tertiary">{t('remote.hostNameHint')}</span>
            </label>

            {shownUrl && (
              <div className="flex flex-col gap-1">
                <p>
                  {t('remote.openThis')} <span className="select-all font-mono">{shownUrl}</span>
                </p>
                {/* A host name means something on this computer passes connections on, as Tailscale's serve does. */}
                {isLoopback(view.address) && !view.hostName && (
                  <p className="text-xs text-state-warning-fg">{t('remote.onlyThisComputer')}</p>
                )}
              </div>
            )}

            <div className="flex flex-col gap-1">
              <label className="flex items-center gap-2">
                <ToggleSwitch
                  checked={contentHidden}
                  onChange={(next) => {
                    // A code that is waiting was made for the other choice.
                    setCode(null);
                    setContentHidden(next);
                  }}
                />
                {t('remote.hideContents')}
              </label>
              <span className="text-xs text-text-tertiary">
                {t(contentHidden ? 'remote.hideContentsOn' : 'remote.hideContentsOff')}
              </span>
            </div>

            <div className="flex flex-wrap items-center gap-3">
              <Button variant="line" disabled={!view.enabled || !view.listening} onClick={() => void createCode()}>
                {t('remote.createCode')}
              </Button>
              {code && secondsLeft > 0 && (
                <span>
                  <span className="select-all font-mono text-lg tracking-widest">{code.code}</span>{' '}
                  <span className="text-text-tertiary">{t('remote.codeExpires', { seconds: secondsLeft })}</span>
                </span>
              )}
            </div>

            <section className="flex flex-col gap-2">
              <h3 className="font-medium">{t('remote.devices')}</h3>
              {view.devices.length === 0 && <p className="text-text-tertiary">{t('remote.noDevices')}</p>}
              {view.devices.map((device) => (
                <div key={device.id} className="flex items-center justify-between gap-3">
                  <div className="min-w-0">
                    <p className="truncate">{device.name}</p>
                    <p className="text-xs text-text-tertiary">
                      {t(device.contentHidden ? 'remote.deviceHidden' : 'remote.deviceFull')}
                      {' · '}
                      {t('remote.lastUsed', {
                        when: new Date(device.lastUsedAt ?? device.createdAt).toLocaleString(),
                      })}
                    </p>
                  </div>
                  <Button variant="line" onClick={() => void removeDevice(device)}>
                    {t('remote.remove')}
                  </Button>
                </div>
              ))}
            </section>
          </>
        )}
      </div>
      {confirmDialog}
    </ConversationDialog>
  );
}
