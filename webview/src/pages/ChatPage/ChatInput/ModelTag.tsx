import { useEffect, useMemo } from 'react';
import { ChevronDownIcon } from '@heroicons/react/20/solid';
import { Tag } from '@/pages/ChatPage/ChatInput/Tag';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useCliConfig } from '@/contexts/CliConfigContext';
import { useFableProbe } from '@/contexts/FableProbeContext';
import { SWITCH_MODEL_EVENT } from '@/pages/ChatPage/ModelSwitchOverlay';
import { useOpenerPress } from './hooks/useOpenerPress';
import { DEFAULT_MODEL_ALIAS, resolveModelInfo, resolveModelLabel, toModelAlias, withFableFallback } from '@/types/models';
import { useCurrentModel } from '@/hooks/useCurrentModel';
import { useModelSwitch } from '@/hooks/useModelSwitch';
import { useVersionInfo } from '@/hooks/useVersionInfo';
import { LoadedMessageType } from '@/types';
import { useShortcutLabel } from '@/shortcuts/registry';
import type { ModelInfo } from '@/types/slashCommand';
import { useTranslation } from '@/i18n';
import { useChatHarness } from '@/hooks/useChatHarness';
import { useEngineCapabilities } from '@/hooks/useEngineCapabilities';

/** Fired by the ⌘/Ctrl+Shift+. shortcut to rotate to the next model. */
export const ROTATE_MODEL_EVENT = 'rotate-model';

/**
 * Last-resort label when `current` can't be matched to any list item — e.g.
 * the CLI reported a model family the selectable list doesn't carry. Humanize
 * the coarse alias ("opus" → "Opus") so the indicator stays meaningful instead
 * of vanishing; fall back to the raw value if even the family is unknown.
 *
 * Showing the raw value is deliberate: a model we can't identify must not be
 * dressed up as "Default", which would claim something we don't know to be
 * true (issue #217).
 */
function fallbackModelLabel(current: string): string {
  const alias = toModelAlias(current);
  if (alias === DEFAULT_MODEL_ALIAS) return current;
  return alias.charAt(0).toUpperCase() + alias.slice(1);
}

/**
 * Always-on indicator of the current session model, a chip in the composer's
 * bottom row (board 2A). Clicking (or ⌘/Ctrl+Shift+M) opens the existing
 * `ModelSwitchOverlay`; ⌘/Ctrl+Shift+. rotates to the next model.
 *
 * The label is the real model name resolved from the CLI model info
 * (see `resolveModelLabel`). If the current model can't be resolved
 * (models not loaded yet), the tag renders nothing.
 */
export function ModelTag({ open }: { /** Its list of models is open. */ open: boolean }) {
  const { t } = useTranslation('chat');
  const { appendMessage } = useChatStreamContext();
  const { controlResponse } = useCliConfig();
  const capabilities = useEngineCapabilities(controlResponse?.response.response.capabilities);
  const switchModel = useModelSwitch();
  const currentModel = useCurrentModel();
  const { probedAvailable } = useFableProbe();
  const native = useChatHarness() === 'native';
  // The chat's own profile and model; a model picked before the first send counts too.
  const { nativeModel, nativeModelChoice } = useChatStreamContext();
  const nativeLabel = nativeModelChoice?.model ?? nativeModel?.model ?? '';
  const labelSource = native && nativeLabel ? nativeLabel : currentModel;
  // The version only gates the Fable fallback, which needs a confirmed probe
  // first. The probe runs from the model picker, which loads the version itself.
  const { cliVersion } = useVersionInfo({ enabled: !native && probedAvailable === true });

  // Memoized on the CLI response so the fallback-augmented array keeps a stable
  // reference across renders (the rotate effect below depends on `models`).
  const models: ModelInfo[] = useMemo(
    () => native ? controlResponse?.response?.response?.models ?? [] : withFableFallback(controlResponse?.response?.response?.models ?? [], cliVersion, probedAvailable),
    [controlResponse, cliVersion, probedAvailable, native],
  );

  useEffect(() => {
    const handleRotate = () => {
      // A native chat has no ordered catalogue of its own: its picker is the switch.
      if (native || !capabilities.modelSwitch) return;
      if (models.length === 0) return;
      const info = resolveModelInfo(models, currentModel);
      const idx = info ? models.indexOf(info) : -1;
      const next = models[(idx + 1) % models.length];

      // Instant local feedback. The CLI's `/model` echo only appears once a
      // message is sent (and not at all if the process has exited), so this is
      // what makes the change visible immediately. The echo is deduped against
      // this notification in UserMessageRenderer, so they never double up; on
      // reload this (ephemeral) notification is gone and the echo takes over.
      appendMessage({
        type: LoadedMessageType.Notification,
        uuid: crypto.randomUUID(),
        timestamp: new Date().toISOString(),
        summary: t('chatInput.modelTag.setModelNotification', { model: resolveModelLabel(next) }),
        modelChangeValue: next.value,
      });
      void switchModel(next.value);
    };

    window.addEventListener(ROTATE_MODEL_EVENT, handleRotate);
    return () => window.removeEventListener(ROTATE_MODEL_EVENT, handleRotate);
  }, [models, currentModel, appendMessage, t, switchModel, capabilities.modelSwitch, native]);

  const rotateHint = useShortcutLabel('rotate-model');

  const opener = {
    ...useOpenerPress(open, () => window.dispatchEvent(new CustomEvent(SWITCH_MODEL_EVENT))),
    'aria-haspopup': 'dialog',
    'aria-expanded': open,
  } as const;

  // Models not loaded yet — nothing meaningful to show. The CLI config arrives
  // shortly and fills this in; this is the ONLY case where the tag is hidden.
  // A native chat keeps its chip even when no profile names a model: the answer
  // has come and there is none, so the chip asks for one and the picker stays
  // reachable.
  if (models.length === 0 && !(native && labelSource)) {
    if (!native || !controlResponse) return null;
    return (
      <Tag title={t('chatInput.modelTag.chooseModel')} {...opener}>
        <span className="truncate">{t('chatInput.modelTag.chooseModel')}</span>
        <ChevronDownIcon className="h-[14px] w-[14px] shrink-0 text-text-tertiary" aria-hidden="true" />
      </Tag>
    );
  }

  // No default fallback here: an unidentified model must show as itself, not
  // masquerade as "Default" (issue #217). The tag still always renders —
  // fallbackModelLabel covers the unmatched case.
  const info = resolveModelInfo(models, labelSource, { allowDefaultFallback: false });
  const label = info ? resolveModelLabel(info) : fallbackModelLabel(labelSource);

  // The label may be ellipsized, so the whole name lives in the tooltip.
  const labelSpans = <>
    <span className="hidden xs:inline truncate max-w-[12rem]">{label}</span>
    <span className="inline xs:hidden truncate max-w-[6rem]">{label.split(' ')[0]}</span>
  </>;

  // A model this chat cannot switch is a fact, not a control: no pointer, no
  // hover, no press, and its tooltip says where the model actually comes from.
  if (!capabilities.modelSwitch) {
    return (
      <span
        data-model-chip="fixed"
        title={`${label} — ${native ? t('chatInput.modelTag.configureNative') : t('chatInput.modelTag.configure')}`}
        className="inline-flex h-[28px] min-w-0 max-w-full items-center gap-[4px] pe-[8px] ps-[10px] text-body text-text-secondary"
      >
        {labelSpans}
      </span>
    );
  }

  return (
    <Tag
      // The label may be ellipsized, so carry the full model name in the
      // tooltip — that is where a truncated custom name stays readable.
      title={`${label} — ${t('chatInput.modelTag.switchModel', { hint: rotateHint })}`}
      {...opener}
    >
      {labelSpans}
      <ChevronDownIcon className="h-[14px] w-[14px] shrink-0 text-text-tertiary" aria-hidden="true" />
    </Tag>
  );
}
