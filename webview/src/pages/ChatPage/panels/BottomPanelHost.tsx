import { useEffect, useState } from 'react';
import { TerminalPanel } from './TerminalPanel';
import { FilesPanel } from './FilesPanel';
import { usePanelOpen } from './panelState';

/**
 * The foot of the chat: the user's terminal and the project file panel.
 *
 * Once either has been opened both stay mounted while hidden, so a terminal keeps
 * its scrollback and its shells, and the file tree keeps its open folders. Before
 * that nothing is mounted: a chat that never uses them pays for nothing (and
 * fetches no directory).
 */
export function BottomPanelHost() {
  const terminal = usePanelOpen('terminal');
  const files = usePanelOpen('files');
  const [everOpened, setEverOpened] = useState(terminal || files);
  useEffect(() => {
    if (terminal || files) setEverOpened(true);
  }, [terminal, files]);
  if (!everOpened) return null;
  return (
    <>
      <TerminalPanel />
      <FilesPanel />
    </>
  );
}
