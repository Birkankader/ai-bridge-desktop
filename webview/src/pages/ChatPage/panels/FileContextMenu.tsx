import { useEffect } from 'react';
import { useTranslation } from '@/i18n';
import type { DirEntry } from './panelFiles';

export interface FileMenuState {
  x: number;
  y: number;
  entry: DirEntry;
}

export type FileMenuAction = 'view' | 'open' | 'reveal' | 'copy' | 'mention';

const ITEM =
  'block w-full rounded px-2 py-1 text-start text-[0.8461rem] text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';

/**
 * The file tree's own right-click menu. Not the app's text menu: these are file
 * actions, so they belong to the row that was pressed.
 */
export function FileContextMenu({
  menu,
  onRun,
  onClose,
}: {
  menu: FileMenuState;
  onRun: (entry: DirEntry, action: FileMenuAction) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation('chat');

  useEffect(() => {
    const close = () => onClose();
    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape') onClose();
    };
    document.addEventListener('mousedown', close);
    document.addEventListener('keydown', escape);
    return () => {
      document.removeEventListener('mousedown', close);
      document.removeEventListener('keydown', escape);
    };
  }, [onClose]);

  return (
    <div
      role="menu"
      aria-label={menu.entry.name}
      className="fixed z-50 min-w-[12rem] rounded-md border border-border-default bg-surface-raised p-1 shadow-xl"
      style={{ top: menu.y, left: menu.x }}
      onMouseDown={(event) => event.stopPropagation()}
    >
      {!menu.entry.isDirectory && (
        <button type="button" role="menuitem" onClick={() => onRun(menu.entry, 'view')} className={ITEM}>
          {t('files.openInViewer')}
        </button>
      )}
      <button type="button" role="menuitem" onClick={() => onRun(menu.entry, 'open')} className={ITEM}>
        {t('files.openFile')}
      </button>
      <button type="button" role="menuitem" onClick={() => onRun(menu.entry, 'reveal')} className={ITEM}>
        {t('files.reveal')}
      </button>
      <button type="button" role="menuitem" onClick={() => onRun(menu.entry, 'copy')} className={ITEM}>
        {t('files.copyPath')}
      </button>
      {!menu.entry.isDirectory && (
        <button type="button" role="menuitem" onClick={() => onRun(menu.entry, 'mention')} className={ITEM}>
          {t('files.mention')}
        </button>
      )}
    </div>
  );
}
