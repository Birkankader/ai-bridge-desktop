import { useEffect, useRef, useState } from 'react';
import { ArrowsPointingInIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { ICON_BUTTON_CLASS } from '@/components/Button';
import type { OfficePerson } from './officeTypes';
import { OfficeScene, type PersonLabel } from './room/OfficeScene';
import './office.css';

interface Props {
  people: readonly OfficePerson[];
  night: boolean;
  /** Draw still frames only. */
  still: boolean;
  label: (person: OfficePerson) => PersonLabel;
  /** The person whose desk the camera comes close to, or null for the whole room. */
  focus?: string | null;
}

/**
 * The room, drawn by {@link OfficeScene} into this box. The scene is made once and told about
 * each change; a computer that cannot draw WebGL gets a sentence instead, and the page lists
 * everyone beside it either way.
 */
export function OfficeRoom({ people, night, still, label, focus = null }: Props) {
  const { t } = useTranslation('office');
  const box = useRef<HTMLDivElement>(null);
  const scene = useRef<OfficeScene | null>(null);
  const [failed, setFailed] = useState(false);
  // The scene is made once, with the options of the moment it is made.
  const optionsRef = useRef({ night, still });
  useEffect(() => {
    optionsRef.current = { night, still };
  });

  useEffect(() => {
    const element = box.current;
    if (!element) return undefined;
    try {
      scene.current = new OfficeScene(element, optionsRef.current);
    } catch (error) {
      console.warn('[office] the room could not be drawn', error);
      setFailed(true);
      return undefined;
    }
    return () => {
      scene.current?.dispose();
      scene.current = null;
    };
  }, []);

  useEffect(() => {
    scene.current?.setOptions({ night, still });
  }, [night, still]);

  useEffect(() => {
    scene.current?.setPeople(people, label);
  }, [people, label]);

  useEffect(() => {
    scene.current?.focus(focus);
  }, [focus]);

  return (
    <div className="relative h-full min-h-0 w-full overflow-hidden">
      {/* Isolated: the name tags carry z-indexes of their own, which must stay under the cards. */}
      <div ref={box} className="office-room absolute inset-0 isolate" role="img" aria-label={t('room.label')} />
      {failed ? (
        <p className="absolute inset-0 flex items-center justify-center px-8 text-center text-sm text-text-secondary">
          {t('room.noWebgl')}
        </p>
      ) : (
        <div className="pointer-events-none absolute bottom-3 start-3 end-3 flex items-end justify-between gap-2">
          <span className="rounded-full bg-surface-overlay/80 px-2.5 py-1 text-xs text-text-tertiary shadow-token-sm backdrop-blur-sm">
            {t('room.hint')}
          </span>
          <button
            type="button"
            className={`${ICON_BUTTON_CLASS} pointer-events-auto bg-surface-overlay/80 shadow-token-sm backdrop-blur-sm`}
            onClick={() => scene.current?.resetView()}
            title={t('room.reset')}
            aria-label={t('room.reset')}
          >
            <ArrowsPointingInIcon className="h-4 w-4" aria-hidden="true" />
          </button>
        </div>
      )}
    </div>
  );
}
