import { useMemo } from 'react';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { SettingKey, ThemeMode } from '@/types/settings';
import { readSceneSetting, sceneThemeOf, type SceneTheme } from './sceneThemes';

/** The live scene the theme is, and what the settings say of its motion; null under any other theme. */
export function useSceneTheme(): { theme: SceneTheme; motion: boolean; lowResource: boolean } | null {
  const settings = useSettingsOrNull()?.settings;
  const chosen = settings?.[SettingKey.THEME] === ThemeMode.SCENE;
  const { id, motion } = readSceneSetting(settings?.[SettingKey.SCENE_THEME]);
  const lowResource = settings?.[SettingKey.LOW_RESOURCE_MODE] === true;
  return useMemo(() => (chosen ? { theme: sceneThemeOf({ id }), motion, lowResource } : null), [chosen, id, motion, lowResource]);
}
