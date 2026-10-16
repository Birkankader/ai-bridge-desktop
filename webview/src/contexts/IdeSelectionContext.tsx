import React, { createContext, useContext, useState, useCallback, useEffect, useRef, ReactNode } from 'react';
import { useIdeSelection, IdeSelectionPayload } from '@/hooks/useIdeSelection';
import { useSessionContext } from './SessionContext';
import { useSettings } from './SettingsContext';
import { SettingKey } from '@/types/settings';
import { resolveInitialInclude } from './ideSelectionInitialState';

interface IdeSelectionContextType {
  /** Explicit draft snapshot, or the live IDE selection when none is attached. */
  currentSelection: IdeSelectionPayload | null;
  /**
   * Whether the next send should prepend the IDE-context tag. Seeded per
   * session from the `attachEditorContext` setting (#237); enabled unless that
   * setting is explicitly false.
   */
  includeSelection: boolean;
  /** Flip the include flag (chip click). */
  toggleIncludeSelection: () => void;
  attachSelection: (selection: IdeSelectionPayload) => void;
}

const IdeSelectionContext = createContext<IdeSelectionContextType>({
  currentSelection: null,
  includeSelection: true,
  toggleIncludeSelection: () => {},
  attachSelection: () => {},
});

export function useIdeSelectionContext() {
  return useContext(IdeSelectionContext);
}

interface Props {
  children: ReactNode;
  /**
   * Shared refs handed down from ChatProviderBridge so the sibling
   * ChatStreamProvider can read the live selection / toggle inside its stable
   * sendMessage callback WITHOUT subscribing to this context (which re-renders
   * on every IDE selection change). Mirrors the inputRef pattern.
   */
  currentSelectionRef?: React.MutableRefObject<IdeSelectionPayload | null>;
  includeSelectionRef?: React.MutableRefObject<boolean>;
}

/**
 * Owns the IDE-context state used by the composer chip and by message
 * injection:
 *  - currentSelection: explicit draft snapshot, falling back to live IDE selection.
 *  - includeSelection: composer include/remove toggle, seeded each session from
 *    the `attachEditorContext` setting and kept session-local thereafter — a
 *    click changes this session only and is never saved back (#237).
 *
 * State lives here (not in ChatStreamProvider) so the chip can re-render on
 * selection changes, while the live values are also mirrored into refs so the
 * outer ChatStreamProvider reads them without re-rendering its consumers.
 */
export function IdeSelectionProvider(props: Props) {
  const { children, currentSelectionRef, includeSelectionRef } = props;
  const { workingDirectory, currentSessionId } = useSessionContext();
  const { currentSelection: liveSelection } = useIdeSelection({ currentWorkingDir: workingDirectory ?? '' });
  const { settings, isLoading } = useSettings();

  // The setting seeds this state; it never receives it back. Start excluded
  // while the value is still unknown — see resolveInitialInclude for why the
  // unknown case leans that way.
  const seeded = resolveInitialInclude({
    isLoading,
    value: settings[SettingKey.ATTACH_EDITOR_CONTEXT],
  });
  const [includeSelection, setIncludeSelection] = useState(seeded);
  // Pins belong to this draft. Navigation (including completion of a new
  // session's first send) releases the pin; the sent message retains its code.
  const scopeKey = JSON.stringify([workingDirectory?.replace(/\/+$/, ''), currentSessionId]);
  const [attached, setAttached] = useState<{ scopeKey: string; selection: IdeSelectionPayload } | null>(null);
  const pinned = attached?.scopeKey === scopeKey ? attached.selection : null;
  const currentSelection = pinned ?? liveSelection;

  const attachSelection = useCallback((selection: IdeSelectionPayload) => {
    if (selection.workingDir.replace(/\/+$/, '') !== (workingDirectory ?? '').replace(/\/+$/, '')) return;
    setAttached({ scopeKey, selection: { ...selection, isExplicit: true } });
    setIncludeSelection(true);
  }, [scopeKey, workingDirectory]);

  useEffect(() => {
    setAttached(previous => previous?.scopeKey === scopeKey ? previous : null);
  }, [scopeKey]);

  // Re-seed on the two events that begin a session's chip state: the settings
  // value first becoming known, and moving to a different session (/clear,
  // reset and new session all land here via the URL-derived id).
  //
  // Keyed on both so a mid-session toggle survives unrelated re-renders: the
  // effect only re-seeds when one of the two keys actually changes, which is
  // what keeps the click session-local.
  const seedKeyRef = useRef<string | null>(null);
  const seedKey = JSON.stringify([isLoading, scopeKey]);
  useEffect(() => {
    if (seedKeyRef.current === seedKey) return;
    seedKeyRef.current = seedKey;
    if (!pinned) setIncludeSelection(seeded);
  }, [seedKey, seeded, pinned]);

  const toggleIncludeSelection = useCallback(() => {
    setIncludeSelection((prev) => !prev);
  }, []);

  // Mirror live values into the shared refs (effect, not during render).
  useEffect(() => {
    if (currentSelectionRef) currentSelectionRef.current = currentSelection;
  }, [currentSelection, currentSelectionRef]);

  useEffect(() => {
    if (includeSelectionRef) includeSelectionRef.current = includeSelection;
  }, [includeSelection, includeSelectionRef]);

  return (
    <IdeSelectionContext.Provider
      value={{ currentSelection, includeSelection, toggleIncludeSelection, attachSelection }}
    >
      {children}
    </IdeSelectionContext.Provider>
  );
}
