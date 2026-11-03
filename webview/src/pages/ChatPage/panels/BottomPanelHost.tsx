import { useEffect, useState } from 'react';
import { TerminalPanel } from './TerminalPanel';
import { FilesPanel } from './FilesPanel';
import { GitPanel } from './GitPanel';
import { PreviewPanel } from './PreviewPanel';
import { usePanelOpen } from './panelState';

/**
 * The foot of the chat: the user's terminal, the project file panel, the Git panel and the controls
 * of the browser preview.
 *
 * Once any has been opened they stay mounted while hidden, so a terminal keeps
 * its scrollback and its shells, the file tree keeps its open folders and a commit
 * message half written is still there. Before that nothing is mounted: a chat that
 * never uses them pays for nothing (and fetches no directory, runs no `git`).
 */
export function BottomPanelHost() {
  const terminal = usePanelOpen('terminal');
  const files = usePanelOpen('files');
  const git = usePanelOpen('git');
  const preview = usePanelOpen('preview');
  const [everOpened, setEverOpened] = useState(terminal || files || git || preview);
  useEffect(() => {
    if (terminal || files || git || preview) setEverOpened(true);
  }, [terminal, files, git, preview]);
  if (!everOpened) return null;
  return (
    <>
      <TerminalPanel />
      <FilesPanel />
      <GitPanel />
      <PreviewPanel />
    </>
  );
}
