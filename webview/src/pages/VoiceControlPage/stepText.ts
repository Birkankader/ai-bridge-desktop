import type { TFunction } from 'i18next';
import type { VoiceStep } from './types';

const KNOWN = new Set([
  'click', 'double_click', 'triple_click', 'right_click', 'middle_click', 'move', 'drag', 'scroll', 'type', 'keys',
  'open_app', 'open_url', 'open_own_browser', 'switch_window', 'window', 'find', 'wait', 'wait_for', 'show', 'clear', 'copy_screen', 'record', 'read_window', 'card',
]);

/** One step in a few words, such as "Clicks “Save”". */
export function stepText(t: TFunction<'voice'>, step: VoiceStep | null | undefined): string {
  const kind = step?.do ?? '';
  if (!step || !kind) return '';
  if (!KNOWN.has(kind)) return t('step.other', { name: kind });
  const text = step.text && step.text.length > 60 ? `${step.text.slice(0, 60)}…` : step.text ?? '';
  const target = step.target ?? '';
  if (kind === 'scroll') return t(step.direction === 'up' ? 'step.scrollUp' : 'step.scroll');
  if (kind === 'window') return t('step.window', { command: step.command ?? '' });
  if (kind === 'open_url') return t('step.open_url', { target: step.url ?? '' });
  if (kind === 'open_own_browser') return t(step.url ? 'step.open_own_browser' : 'step.open_own_browser_plain', { target: step.url ?? '' });
  if (kind === 'keys') return t('step.keys', { keys: step.keys ?? '' });
  if (['type', 'find', 'wait_for', 'show'].includes(kind)) {
    return t(text ? `step.${kind as 'type'}` : 'step.show_plain', { text });
  }
  return target ? t(`step.${kind as 'click'}`, { target }) : t(`step.${kind as 'click'}_plain`, { defaultValue: t('step.other', { name: kind }) });
}
