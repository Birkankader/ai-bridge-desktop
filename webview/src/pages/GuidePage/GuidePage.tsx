import { useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { ArrowRightIcon, MagnifyingGlassIcon, SparklesIcon } from '@heroicons/react/24/outline';
import { openWhatsNew, useWhatsNew } from '@/components/WhatsNew/whatsNewStore';
import { useAppUpdateOrNull } from '@/contexts/AppUpdateContext';
import { PageHeader } from '@/components/AppShell/PageHeader';
import { TOGGLE_COMMAND_PALETTE_EVENT } from '@/components/AppShell/railState';
import { useStaticDocumentTitle } from '@/hooks';
import { useNewBuiltInChat } from '@/hooks/useNewBuiltInChat';
import { useTranslation } from '@/i18n';
import { SUPPORTED_LOCALES } from '@/i18n/languageMap';
import { useEveryLanguage } from '@/i18n/useEveryLanguage';
import { setPendingComposerText } from '@/pages/ChatPage/ChatInput/composerEvents';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { comboLabel, shortcutLabel, useShortcutsVersion } from '@/shortcuts/registry';
import { openBoard } from '@/utils/openBoard';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { openNativeSetup } from '@/utils/openNativeSetup';
import { openTeams } from '@/utils/openTeams';
import { searchItems } from '@/utils/textSearch';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { resolveChatHarness } from '@/hooks/useChatHarness';
import { SettingKey } from '@/types/settings';
import { GUIDE_SECTIONS, GUIDE_TOPICS, type GuideTopic } from './topics';

const FOCUS = 'focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-border-focus';
const CARD = 'rounded-[12px] border border-border-subtle bg-surface-raised shadow-token-sm';
// A page's name can be long: the button then takes a second line instead of spilling out of its shape.
const TRY = `inline-flex min-h-[28px] items-center gap-1.5 rounded-[8px] bg-accent-primary-subtle px-2.5 py-1 text-start text-xs font-medium text-accent-primary-hover transition-colors hover:bg-surface-hover disabled:opacity-50 disabled:hover:bg-accent-primary-subtle ${FOCUS}`;

/**
 * The keys the texts name, as they are bound now: a text says `{{paletteKey}}` and the user reads
 * the key that really opens the palette on this machine, also after they changed it in Settings.
 */
function useKeyLabels(): Record<string, string> {
  // Drawn again when a binding changes.
  useShortcutsVersion();
  return {
    paletteKey: shortcutLabel('command-palette'),
    newChatKey: shortcutLabel('new-chat'),
    newWindowKey: shortcutLabel('new-window'),
    searchChatsKey: shortcutLabel('search-chats'),
    railKey: shortcutLabel('toggle-rail'),
    settingsKey: shortcutLabel('open-settings'),
    findKey: shortcutLabel('find-in-chat'),
    terminalKey: shortcutLabel('toggle-terminal'),
    taskBoardKey: shortcutLabel('toggle-task-board'),
    mentionKey: shortcutLabel('mention-file'),
    modelKey: shortcutLabel('switch-model'),
    modeKey: comboLabel('Shift+Tab'),
    interruptKey: comboLabel('Alt+Enter'),
  };
}

interface ShownTopic {
  topic: GuideTopic;
  title: string;
  body: string;
  how: string;
}

function TopicCard({ shown, step, tryLabel, disabledWhy, onTry }: {
  shown: ShownTopic;
  /** Its place on the path, for a topic of the first section. */
  step?: number;
  tryLabel?: string;
  /** Why the button cannot work from where the window is. */
  disabledWhy?: string;
  onTry: () => void;
}) {
  const { t } = useTranslation('guide');
  const Icon = shown.topic.icon;
  const headingId = `guide-topic-${shown.topic.id}`;
  return (
    <li className={`flex flex-col gap-2.5 p-4 ${CARD}`} data-guide-topic={shown.topic.id} aria-labelledby={headingId}>
      <div className="flex items-center gap-3">
        <span aria-hidden="true" className="grid h-8 w-8 shrink-0 place-items-center rounded-full bg-accent-primary-subtle text-sm font-semibold text-accent-primary-hover">
          {step ?? <Icon className="h-4 w-4" />}
        </span>
        <h3 id={headingId} className="min-w-0 flex-1 text-sm font-semibold leading-snug text-text-primary">{shown.title}</h3>
      </div>
      <p className="text-label leading-relaxed text-text-secondary">{shown.body}</p>
      <p className="border-s-2 border-border-default ps-3 text-label leading-relaxed text-text-primary">
        <span className="font-medium">{t('how')}</span> {shown.how}
      </p>
      {tryLabel && (
        <div className="mt-auto pt-1">
          <button type="button" className={TRY} onClick={onTry} disabled={disabledWhy !== undefined} title={disabledWhy}>
            {tryLabel}<ArrowRightIcon className="h-3.5 w-3.5 rtl:rotate-180" aria-hidden="true" />
          </button>
        </div>
      )}
    </li>
  );
}

/**
 * The guide: what the app can do, each thing named by the job the user wants done, with how to do
 * it and a button that takes them there. A page of the app shell that belongs to no project. It
 * holds no state of its own and asks the core for nothing: its texts are in the `guide` catalog,
 * so they come with the app and change with it, and every button does what another part of the
 * app already does.
 */
export function GuidePage() {
  const { t } = useTranslation('guide');
  useStaticDocumentTitle(t('title'));
  const navigate = useNavigate();
  const keys = useKeyLabels();
  // A draft is plain words, so a chat on any agent takes it.
  const { block, startWith } = useNewBuiltInChat(true);
  const [query, setQuery] = useState('');
  // Draws the page again once they are there: a search takes the words of every language of the app.
  useEveryLanguage();
  const news = useWhatsNew(useAppUpdateOrNull()?.currentVersion ?? null);
  const newChatHarness = resolveChatHarness(null, useSettingsOrNull()?.settings[SettingKey.HARNESS]);

  // Twenty-odd short texts: read and filtered at each draw, with nothing to keep in step.
  const textsOf = (topic: GuideTopic, lng?: string): ShownTopic => ({
    topic,
    title: t(`topics.${topic.id}.title`, { lng }),
    body: t(`topics.${topic.id}.body`, { ...keys, lng }),
    how: t(`topics.${topic.id}.how`, { ...keys, lng }),
  });
  const topicTexts = GUIDE_TOPICS.map(topic => textsOf(topic));
  const found = searchItems(topicTexts, query, ({ topic }) => {
    const texts = SUPPORTED_LOCALES.map(lng => textsOf(topic, lng));
    return { label: texts.map(({ title }) => title), rest: texts.map(({ body, how }) => `${body} ${how}`).join(' ') };
  });
  const searching = query.trim() !== '';
  const shown = searching ? found.items : topicTexts;

  const run = (topic: GuideTopic) => {
    const action = topic.action;
    if (!action) return;
    switch (action.kind) {
      case 'settings': void openSettingsAt(action.route, { agent: action.agent, settingId: action.settingId }); break;
      // The setup configures the built-in agent; a user whose new chats start on another agent
      // connects that one in Settings.
      case 'setup':
        if (newChatHarness === 'native') openNativeSetup();
        else void openSettingsAt(Route.SETTINGS_MODEL);
        break;
      case 'teams': openTeams({ tab: action.tab }); break;
      case 'board': openBoard(action.tab); break;
      case 'scheduled': navigate(withWorkingDir(routeToPath(Route.SCHEDULED_TASKS))); break;
      case 'mail': navigate(withWorkingDir(routeToPath(Route.MAIL))); break;
      case 'palette': window.dispatchEvent(new CustomEvent(TOGGLE_COMMAND_PALETTE_EVENT)); break;
      case 'draft': startWith(() => setPendingComposerText(t(`topics.${topic.id}.draft`), true)); break;
    }
  };

  const cards = (topics: ShownTopic[]) => (
    <ul className="grid grid-cols-1 gap-3 md:grid-cols-2">
      {topics.map(each => {
        const { topic } = each;
        const action = topic.action;
        return (
          <TopicCard
            key={topic.id}
            shown={each}
            // The first section is a path: a topic keeps its number while others are filtered away.
            step={topic.section === 'start' ? GUIDE_TOPICS.filter(other => other.section === 'start').indexOf(topic) + 1 : undefined}
            tryLabel={action ? t(`topics.${topic.id}.try`) : undefined}
            disabledWhy={action?.kind === 'draft' && block ? t('needsWindow') : undefined}
            onTry={() => run(topic)}
          />
        );
      })}
    </ul>
  );

  return (
    <div className="scene-through flex h-full flex-col bg-surface-base">
      <PageHeader back title={t('title')} />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto w-full max-w-4xl space-y-8 px-5 py-8">
          <div className="space-y-4">
            <h2 className="text-xl font-semibold tracking-tight text-text-primary">{t('heading')}</h2>
            <p className="max-w-[68ch] text-sm leading-relaxed text-text-secondary">{t('intro')}</p>
            <div className="flex flex-wrap items-center gap-3">
              <label className="flex h-[36px] min-w-[240px] max-w-md flex-1 items-center gap-2 rounded-[10px] border border-border-subtle bg-surface-overlay px-3 text-text-secondary transition-colors focus-within:border-border-focus hover:border-border-default">
                <MagnifyingGlassIcon className="h-4 w-4 shrink-0" aria-hidden="true" />
                <input
                  type="search"
                  value={query}
                  onChange={event => setQuery(event.target.value)}
                  placeholder={t('search')}
                  aria-label={t('search')}
                  className="min-w-0 flex-1 bg-transparent text-sm text-text-primary outline-none placeholder:text-text-tertiary"
                />
              </label>
              {/* There while the running version has the notes of its update to show again. */}
              {news && (
                <button type="button" onClick={openWhatsNew} className={`${TRY} h-[36px] px-3`}>
                  <SparklesIcon className="h-4 w-4" aria-hidden="true" />{t('whatsNew.button', { version: news.version })}
                </button>
              )}
            </div>
          </div>
          {shown.length === 0 && (
            <p role="status" className="rounded-[12px] border border-dashed border-border-subtle px-6 py-10 text-center text-sm text-text-tertiary">{t('none')}</p>
          )}
          {found.close && shown.length > 0 && <p role="status" className="text-sm text-text-secondary">{t('close')}</p>}
          {/* What a search finds is one list, the best first: under the headings a topic that only
              mentions the words would stand above the one that is about them. */}
          {searching ? cards(shown) : GUIDE_SECTIONS.map(section => {
            const headingId = `guide-section-${section}`;
            return (
              <section key={section} aria-labelledby={headingId} className="space-y-3">
                <div className="space-y-1">
                  <h2 id={headingId} className="text-sm font-semibold text-text-primary">{t(`sections.${section}.title`)}</h2>
                  <p className="text-xs text-text-tertiary">{t(`sections.${section}.hint`)}</p>
                </div>
                {cards(shown.filter(each => each.topic.section === section))}
              </section>
            );
          })}
        </div>
      </div>
    </div>
  );
}
