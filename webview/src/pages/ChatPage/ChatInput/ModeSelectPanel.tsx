import { useRef } from 'react';
import { InputMode, INPUT_MODES } from '../../../types/chatInput';
import { ModeIcon } from './ModeIcon';
import { CheckIcon } from '@heroicons/react/16/solid';
import { EffortSlider, EffortIcon } from '@/components/EffortSlider';
import { useEffort } from '@/hooks/useEffort';
import { useTranslation } from '@/i18n';
import { agentName, useChatHarness } from '@/hooks/useChatHarness';
import { ChatGrantsRow } from './ChatGrantsRow';
import { useChoiceKeys } from './hooks/useChoiceKeys';

interface Props {
  modes: InputMode[];
  currentMode: InputMode;
  onSelect: (mode: InputMode) => void;
}

/**
 * Mode select panel. Pops up when the input's mode tag is clicked and shows the available permission modes
 * with icon + label + description (based on the Cursor extension layout). Below the divider sits the
 * same Effort slider as the slash command panel (only when the model supports effort).
 * The current mode is shown with a highlight + check mark, and has the keyboard as the panel opens.
 */
export function ModeSelectPanel(props: Props) {
  const { modes, currentMode, onSelect } = props;
  const { supportsEffort, def } = useEffort();
  const { t } = useTranslation('chat');
  // Who runs this chat: the permission modes are the agent's behaviour, so the
  // descriptions name it instead of assuming "Claude" (readability brief).
  const harness = useChatHarness();
  const agent = agentName(harness);
  const panelRef = useRef<HTMLDivElement>(null);
  const moveFocus = useChoiceKeys(panelRef);

  return (
    <div
      ref={panelRef}
      data-escape-layer="modes"
      role="group"
      aria-label={t('chatInput.modeSelectPanel.modes')}
      onKeyDown={moveFocus}
      className="flex w-full min-w-0 flex-col gap-0.5 rounded-lg border border-border-subtle bg-surface-raised py-1.5 shadow-lg"
    >
      <div className="flex items-center justify-between px-3 py-1.5 text-caption text-text-tertiary">
        <span>{t('chatInput.modeSelectPanel.modes')}</span>
        <span className="flex items-center gap-1">
          <kbd className="rounded bg-surface-hover px-1.5 py-0.5 text-2xs">⇧</kbd>
          <span>+</span>
          <kbd className="rounded bg-surface-hover px-1.5 py-0.5 text-2xs">tab</kbd>
          <span>{t('chatInput.modeSelectPanel.toSwitch')}</span>
        </span>
      </div>

      {modes.map((m) => {
        const config = INPUT_MODES[m];
        const selected = m === currentMode;
        return (
          <button
            key={m}
            type="button"
            aria-pressed={selected}
            data-chosen={selected || undefined}
            onClick={() => onSelect(m)}
            className={`mx-1 flex items-start gap-2.5 rounded-md px-2.5 py-2 text-start transition-colors focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus ${
              selected ? 'bg-surface-hover' : 'hover:bg-surface-hover'
            }`}
          >
            <span className="mt-0.5 flex-shrink-0 text-text-secondary">
              <ModeIcon mode={m} className="w-5 h-5" />
            </span>
            <div className="min-w-0 flex-1">
              <div className="text-label font-medium text-text-primary">{t(`aibridge:modes.${m}.label`, { defaultValue: config.label })}</div>
              <div className="text-2xs text-text-tertiary">{t(`aibridge:modes.${m}.description`, { defaultValue: config.description, agent })}</div>
            </div>
            {selected && <CheckIcon className="mt-0.5 h-4 w-4 flex-shrink-0 text-text-secondary" />}
          </button>
        );
      })}

      {/* What a built-in chat remembers as allowed, with a way to make it ask again. */}
      {harness === 'native' && <ChatGrantsRow />}

      {/* Effort slider below the divider (when the model supports effort). Same component as the slash command panel. */}
      {supportsEffort && (
        <>
          <div className="mx-1 my-1 border-t border-border-subtle" />
          <div className="mx-1 flex items-center gap-2.5 rounded-md px-2.5 py-2">
            <span className="flex-shrink-0 text-text-secondary">
              <EffortIcon className="h-5 w-5" />
            </span>
            <div className="min-w-0 flex-1 text-label font-medium text-text-primary">
              {t('chatInput.modeSelectPanel.effort')} <span className="font-normal text-text-tertiary">({def.label})</span>
            </div>
            <EffortSlider />
          </div>
        </>
      )}
    </div>
  );
}
