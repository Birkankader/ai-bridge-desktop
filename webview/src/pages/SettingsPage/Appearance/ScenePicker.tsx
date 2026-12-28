import { useEffect, useId, useRef } from 'react';
import { Button } from '@/components/Button';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useTranslation } from '@/i18n';
import { fitScene, loadScene, startScene, STILL_TIME } from '@/theme/SceneBackground';
import { setScenePlayAnyway, useSceneMotion } from '@/theme/sceneMotion';
import { SCENE_THEMES, type SceneTheme, type SceneThemeSetting } from '@/theme/sceneThemes';
import { RadioCard } from './RadioCard';

const KEY = 'appearance.theme';
/** The window a picture is taken of. */
const PICTURE = { width: 960, height: 480 };

/** The pictures are taken one after another, so opening the page never stalls. */
let queue: Promise<void> = Promise.resolve();

/** A still of the scene, drawn by the scene itself. */
export function ScenePicture({ theme }: { theme: SceneTheme }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    let gone = false;
    queue = queue.then(async () => {
      await new Promise((resolve) => setTimeout(resolve));
      const canvas = ref.current;
      if (gone || !canvas) return;
      const scene = await loadScene(theme);
      fitScene(canvas, theme, PICTURE.width, PICTURE.height);
      const instance = startScene(scene, canvas, theme, PICTURE.width, PICTURE.height);
      instance?.render(STILL_TIME, 0);
      instance?.destroy();
    }).catch((error: unknown) => console.warn('[scene] no picture of a scene:', error));
    return () => { gone = true; };
  }, [theme]);
  return (
    <span aria-hidden="true" className="relative block aspect-[2/1] w-full overflow-hidden border-b border-border-default">
      <canvas ref={ref} className="scene-tiles absolute inset-0 h-full w-full" />
    </span>
  );
}

/** The live scenes to choose from, and whether the chosen one moves. */
export function ScenePicker({ value, lowResource, onChange }: {
  value: SceneThemeSetting;
  lowResource: boolean;
  onChange: (value: SceneThemeSetting) => void;
}) {
  const { t } = useTranslation('settings');
  const group = useId();
  const { reason, playAnyway } = useSceneMotion(lowResource);
  return (
    <div className="mt-4 flex flex-col gap-3">
      <label className="flex items-center justify-between gap-3 text-sm text-text-secondary">
        {t(`${KEY}.sceneMotion`)}
        <ToggleSwitch size="small" checked={value.motion} ariaLabel={t(`${KEY}.sceneMotion`)}
          onChange={(motion) => onChange({ ...value, motion })} />
      </label>
      {value.motion && reason && (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border-default px-3 py-2 text-sm text-text-secondary">
          <span>{t(playAnyway ? `${KEY}.sceneStill.anyway` : `${KEY}.sceneStill.${reason}`)}</span>
          <Button size="sm" onClick={() => setScenePlayAnyway(!playAnyway)}>
            {t(playAnyway ? `${KEY}.sceneStill.stop` : `${KEY}.sceneStill.play`)}
          </Button>
        </div>
      )}
      <div role="radiogroup" aria-label={t(`${KEY}.sceneLabel`)} className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,8.5rem),1fr))] gap-2">
        {SCENE_THEMES.map((theme) => (
          <RadioCard key={theme.id} name={group} value={theme.id} label={t(`${KEY}.scenes.${theme.id}`)}
            checked={value.id === theme.id} onChoose={() => onChange({ ...value, id: theme.id })}>
            <ScenePicture theme={theme} />
          </RadioCard>
        ))}
      </div>
    </div>
  );
}
