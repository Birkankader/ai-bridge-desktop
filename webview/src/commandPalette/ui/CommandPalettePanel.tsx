import React, { useRef, useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { PanelSection, PanelItem } from '@/types/commandPalette';
import { useChatHarness } from '@/hooks/useChatHarness';
import { useVersionInfo } from '@/hooks/useVersionInfo';
import { openGuide } from '@/utils/openGuide';
import { APP_NAME } from '@/config/app';
import { PanelSectionComponent } from './PanelSectionComponent';

interface CommandPalettePanelProps {
  sections: PanelSection[];
  selectedSectionIndex: number;
  selectedItemIndex: number;
  /** Current slash-command filter text, forwarded so items can highlight matches. */
  filterQuery?: string;
  onItemClick: (sectionIndex: number, itemIndex: number) => void;
  onItemExecute: (item: PanelItem) => void;
  onClose: () => void;
}

export const CommandPalettePanel: React.FC<CommandPalettePanelProps> = ({
  sections,
  selectedSectionIndex,
  selectedItemIndex,
  filterQuery,
  onItemClick,
  onItemExecute,
  onClose,
}) => {
  const { t } = useTranslation('commandPalette');
  const panelRef = useRef<HTMLDivElement>(null);
  const selectedItemRef = useRef<HTMLDivElement>(null);
  const { pluginVersion, cliVersion, refresh: refreshVersion, isLoading: versionRefreshing } = useVersionInfo();
  // Only a Claude Code chat runs on that program, so only there its version has a place at the foot.
  const claude = useChatHarness() === 'claude';

  // Clicking the version text re-queries the CLI version — same action as the
  // Settings › Updates & about refresh button (both hit the shared [GET_VERSION] query).
  const handleVersionRefresh = async (e: React.MouseEvent<HTMLButtonElement>) => {
    e.preventDefault();
    e.stopPropagation();
    if (versionRefreshing) return;
    await refreshVersion();
  };

  // Auto-scroll selected item into view
  useEffect(() => {
    selectedItemRef.current?.scrollIntoView({
      behavior: 'smooth',
      block: 'nearest',
    });
  }, [selectedSectionIndex, selectedItemIndex]);

  // Click outside to close.
  //
  // The listener is attached a tick late on purpose. A mousedown elsewhere can
  // be what opens this panel in the first place: picking a file from the mention
  // dropdown settles the mention, which hands the shared slot back to the
  // command panel (issue #236) and mounts this component while that very
  // mousedown is still propagating. Attaching synchronously would let the panel
  // catch the click that created it, see a target outside itself, and close
  // immediately, so `/command @file ` lost its panel on a mouse pick while a
  // keyboard pick kept it (issue #373). Deferring puts the listener in place
  // only after the current event has finished dispatching.
  useEffect(() => {
    const handleClickOutside = (e: MouseEvent) => {
      if (panelRef.current && !panelRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const timer = setTimeout(() => {
      document.addEventListener('mousedown', handleClickOutside);
    }, 0);
    return () => {
      clearTimeout(timer);
      document.removeEventListener('mousedown', handleClickOutside);
    };
  }, [onClose]);

  if (sections.length === 0) {
    return null;
  }

  return (
    <div
      ref={panelRef}
      data-slash-panel
      className="slash-command-panel absolute bottom-full start-0 z-30 mb-2 max-h-[320px] w-full overflow-y-auto rounded-lg border border-border-default bg-surface-raised shadow-token-md"
    >
      {sections.map((section, sectionIndex) => (
        <PanelSectionComponent
          key={section.id}
          section={section}
          sectionIndex={sectionIndex}
          selectedSectionIndex={selectedSectionIndex}
          selectedItemIndex={selectedItemIndex}
          selectedItemRef={selectedItemRef}
          query={filterQuery}
          onItemClick={onItemClick}
          onItemExecute={onItemExecute}
        />
      ))}

      <div>
        {/* Mobile */}
        <div className="text-sm block xs:hidden px-3 pt-2 pb-3 -mt-2.5">
          <div className="flex items-center justify-between py-2">
            <span className="text-text-secondary/80 leading-none">{APP_NAME} v{pluginVersion}</span>

            <button type="button" className="text-text-tertiary underline hover:text-text-secondary" onClick={() => { onClose(); openGuide(); }}>
              {t('support.viewHelpDocs')}
            </button>
          </div>

          {claude && (
            <div className="flex items-center justify-between py-2">
              <button
                  type="button"
                  onClick={handleVersionRefresh}
                  disabled={versionRefreshing}
                  title={t('panel.refreshVersion')}
                  className="text-text-secondary/80 hover:text-text-secondary hover:underline disabled:opacity-60 disabled:cursor-not-allowed cursor-pointer"
              >
                {cliVersion ? `Claude Code v${cliVersion}` : 'Claude Code'}
              </button>
            </div>
          )}
        </div>

        {/* PC */}
        <div className=" text-2xs hidden xs:flex items-center justify-between px-3 pt-2 pb-3 -mt-2.5">
          <div className="flex items-center gap-3">
            <button type="button" className="text-text-tertiary underline hover:text-text-secondary" onClick={() => { onClose(); openGuide(); }}>
              {t('support.viewHelpDocs')}
            </button>
          </div>
          <div className="text-text-secondary/80">
            {claude && cliVersion ? (
                <>
                  <span>{`${APP_NAME} v${pluginVersion} · `}</span>
                  {/* "Claude Code <version>" is the clickable unit — the plugin version
                  (left) doesn't change at runtime, so refetching it makes no sense. */}
                  <button
                      type="button"
                      onClick={handleVersionRefresh}
                      disabled={versionRefreshing}
                      title={t('panel.refreshVersion')}
                      className="hover:text-text-secondary hover:underline disabled:opacity-60 disabled:cursor-not-allowed cursor-pointer"
                  >
                    {cliVersion ? `Claude Code v${cliVersion}` : 'Claude Code'}
                  </button>
                </>
            ) : (
                <span>{`${APP_NAME} v${pluginVersion}`}</span>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
