import type { ReactNode } from 'react';
import { ArrowDownTrayIcon, SparklesIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { canInstallAnyway, downloadPercent, installStatusText, isInstalling } from '@/components/AppUpdate/installStatus';
import { markWhatsNewSeen, openWhatsNew, useWhatsNew } from '@/components/WhatsNew/whatsNewStore';
import { useAppUpdateOrNull } from '@/contexts/AppUpdateContext';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

interface CardProps {
  icon: ReactNode;
  title: string;
  note?: string | null;
  /** The X; absent while there is nothing to put away (an install that runs). */
  onDismiss?: () => void;
  children?: ReactNode;
}

function Card({ icon, title, note, onDismiss, children }: CardProps) {
  const { t } = useTranslation('aibridge');
  return (
    <div
      role="status"
      data-testid="rail-update-card"
      className="shrink-0 space-y-2 rounded-[10px] border border-accent-primary bg-accent-primary-subtle p-2.5"
    >
      <div className="flex items-start gap-2">
        <span aria-hidden="true" className="mt-px shrink-0 text-accent-primary-hover">{icon}</span>
        <span className="min-w-0 flex-1 break-words">
          <span className="block text-label font-semibold text-text-primary">{title}</span>
          {note && <span className="mt-0.5 block text-caption text-text-secondary">{note}</span>}
        </span>
        {onDismiss && (
          <button
            type="button"
            onClick={onDismiss}
            aria-label={t('updates.dismiss')}
            title={t('updates.dismiss')}
            className="shrink-0 rounded p-0.5 text-text-secondary hover:bg-surface-hover hover:text-text-primary"
          >
            <XMarkIcon className="h-4 w-4" aria-hidden="true" />
          </button>
        )}
      </div>
      {children}
    </div>
  );
}

/**
 * The card above the user's name at the foot of the rail that tells of updates of AI Bridge itself. While
 * a newer version is on offer: its number, "Install and restart", how an install goes and why one
 * waits, with the same state and the same "not now" as the `UpdateBanner`, which takes its place while
 * the rail is away. After the update: the version it brought and the way to its release notes, until
 * they were opened or the card was closed, in any window.
 */
export function RailUpdateCard({ onNavigate }: { onNavigate: () => void }) {
  const { t } = useTranslation('aibridge');
  const update = useAppUpdateOrNull();
  const settings = useSettingsOrNull();
  const notes = useWhatsNew(update?.currentVersion ?? null);

  if (update?.available && update.bannerVisible) {
    const { available, install, installAndRestart, dismiss } = update;
    const installing = isInstalling(install);
    const anyway = canInstallAnyway(install);
    const percent = install.phase === 'downloading' ? downloadPercent(install) : null;
    const status = installStatusText(t, install, available.version);
    // Without settings (a page rendered on its own) the default is assumed: on.
    const automatic = settings?.settings[SettingKey.AUTO_INSTALL_UPDATES] !== false;
    return (
      <Card
        icon={<ArrowDownTrayIcon className="h-4 w-4" />}
        title={t('updates.bannerMessage', { version: available.version })}
        note={status ?? (automatic ? t('updates.autoNote') : null)}
        onDismiss={installing ? undefined : dismiss}
      >
        {percent !== null && (
          <progress value={percent} max={100} aria-label={status ?? undefined} className="block h-1.5 w-full appearance-none overflow-hidden rounded [&::-webkit-progress-bar]:bg-surface-pressed [&::-webkit-progress-value]:bg-accent-primary" />
        )}
        {!installing && (
          <Button
            variant="primary"
            className="w-full"
            onClick={() => void installAndRestart(anyway ? { allowBackgroundTasks: true } : undefined)}
          >
            {anyway ? t('updates.installAnyway') : t('updates.install')}
          </Button>
        )}
      </Card>
    );
  }

  if (!notes || notes.seen) return null;
  return (
    <Card
      icon={<SparklesIcon className="h-4 w-4" />}
      title={t('updates.updated', { version: notes.version.replace(/^v/i, '') })}
      onDismiss={() => markWhatsNewSeen(notes.version)}
    >
      <Button variant="primary" className="w-full" onClick={() => { openWhatsNew(); onNavigate(); }}>
        {t('updates.seeWhatsNew')}
      </Button>
    </Card>
  );
}
