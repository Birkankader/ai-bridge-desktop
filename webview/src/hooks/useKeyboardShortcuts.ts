import { useEffect } from 'react';
import { useCommandPaletteRegistry } from '@/commandPalette/CommandPaletteProvider';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { setShortcutOverrides } from '@/shortcuts/registry';
import { SettingKey } from '@/types/settings';

/**
 * Hook to handle keyboard shortcuts in the WebView.
 * Delegates to KeyboardRegistry for all shortcut handling, and hands the bindings
 * stored in the settings to the shortcut registry (`@/shortcuts/registry`), which
 * is what every binding's `match` asks.
 */
export function useKeyboardShortcuts() {
  const { keyboardRegistry } = useCommandPaletteRegistry();
  const stored = useSettingsOrNull()?.settings[SettingKey.SHORTCUTS];

  useEffect(() => {
    setShortcutOverrides(stored);
  }, [stored]);

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (keyboardRegistry.handleKeyEvent(e)) {
        e.preventDefault();
        e.stopPropagation();
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [keyboardRegistry]);
}
