import { useEffect } from 'react';
import { getAdapter } from '@/adapters';
import { useThemeContext } from '@/contexts/ThemeContext';
import { useBridgeConnected } from './useBridgeConnected';

/**
 * Makes the window's native frame and background follow the UI palette, at
 * start and whenever the theme changes (including a SYSTEM change), so native
 * dialogs and menus match and a resize never shows a white edge. The CSS
 * `color-scheme` is already set per theme in index.css.
 */
export function useWindowTheme(): void {
  const { isDark } = useThemeContext();
  // The first report can come before the IPC connection is up; sending again on
  // connect is what makes the start-time theme reach the host.
  const connected = useBridgeConnected();
  useEffect(() => {
    if (!connected) return;
    getAdapter().setWindowTheme(isDark ? 'dark' : 'light');
  }, [isDark, connected]);
}
