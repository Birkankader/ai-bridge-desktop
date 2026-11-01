import { describe, expect, it } from 'vitest';
import i18n from '../config';
import { resources } from './allCatalogs';

/**
 * Claude wording that reachable-from-native strings used to carry. The chat
 * names whoever runs it, so these sentences take the agent's name as an
 * interpolation; a Claude Code chat still reads "Claude", a native chat reads
 * "AI Bridge". The mode descriptions and the permission feedback were fixed
 * earlier; these are the ones left in chat, approval, plan and permission text.
 */
const LOCALES = ['ar', 'de', 'en', 'es', 'fa', 'fr', 'pt', 'ru', 'tr'];

const KEYS: ReadonlyArray<readonly [string, string]> = [
  ['chat', 'acceptPlan.textareaPlaceholder'],
  ['chat', 'permissionBanner.textareaPlaceholder'],
  ['chat', 'approvalPanel.defaultTextareaPlaceholder'],
  ['chat', 'diffPage.baseChanged.noLongerApplies'],
  ['chat', 'apiRecovery.stoppedHintOutput'],
];

function read(locale: string, namespace: string, path: string): unknown {
  return path.split('.').reduce<unknown>(
    (node, key) => (node && typeof node === 'object' ? (node as Record<string, unknown>)[key] : undefined),
    resources[locale][namespace],
  );
}

describe('wording that named Claude in a chat another agent runs', () => {
  it.each(LOCALES)('%s names the running agent instead', (locale) => {
    for (const [namespace, path] of KEYS) {
      const text = read(locale, namespace, path);
      expect(typeof text, `${locale} ${path}`).toBe('string');
      expect(text, `${locale} ${path}`).toContain('{{agent}}');
      expect(text, `${locale} ${path}`).not.toMatch(/Claude/);
    }
  });

  it('reads Claude in a Claude Code chat and the product name in a native one', async () => {
    const previous = i18n.language;
    try {
      await i18n.changeLanguage('en');
      expect(i18n.t('chat:permissionBanner.textareaPlaceholder', { agent: 'Claude' }))
        .toBe('Tell Claude what to do instead');
      expect(i18n.t('chat:permissionBanner.textareaPlaceholder', { agent: 'AI Bridge' }))
        .toBe('Tell AI Bridge what to do instead');
    } finally {
      await i18n.changeLanguage(previous);
    }
  });
});

describe('the approved-command count', () => {
  it('reads one command in the singular and two in the plural', async () => {
    const previous = i18n.language;
    try {
      await i18n.changeLanguage('en');
      expect(i18n.t('chat:checkpoints.commandCount', { count: 1 })).toBe('1 approved command ran in this turn.');
      expect(i18n.t('chat:checkpoints.commandCount', { count: 2 })).toBe('2 approved commands ran in this turn.');
    } finally {
      await i18n.changeLanguage(previous);
    }
  });
});
