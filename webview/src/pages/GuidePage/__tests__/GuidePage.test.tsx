import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { TOGGLE_COMMAND_PALETTE_EVENT } from '@/components/AppShell/railState';
import en from '@/i18n/locales/en/guide.json';
import tr from '@/i18n/locales/tr/guide.json';
import { pendingComposerTextIsForAnyAgent, takePendingComposerText } from '@/pages/ChatPage/ChatInput/composerEvents';
import { Route } from '@/router/routes';

const openSettingsAt = vi.fn();
vi.mock('@/utils/openSettingsAt', () => ({
  openSettingsAt: (route: unknown, at?: { settingId?: string }) => (at?.settingId ? openSettingsAt(route, at.settingId) : openSettingsAt(route)),
}));
const openTeams = vi.fn();
vi.mock('@/utils/openTeams', () => ({ openTeams: (options?: unknown) => openTeams(options) }));
const openBoard = vi.fn();
vi.mock('@/utils/openBoard', () => ({ openBoard: (tab?: string) => openBoard(tab) }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send: vi.fn(), subscribe: () => () => {} }) }));

const chat = vi.hoisted(() => ({
  block: null as 'noProject' | 'notBuiltIn' | null,
  anyAgent: undefined as boolean | undefined,
  startWith: vi.fn((prepare: () => void) => prepare()),
}));
vi.mock('@/hooks/useNewBuiltInChat', () => ({
  useNewBuiltInChat: (anyAgent?: boolean) => {
    chat.anyAgent = anyAgent;
    return { block: chat.block, startWith: chat.startWith };
  },
}));

const harness = vi.hoisted(() => ({ value: 'native' as string | undefined }));
vi.mock('@/contexts/SettingsContext', () => ({ useSettingsOrNull: () => ({ settings: { harness: harness.value } }) }));
const openNativeSetup = vi.fn();
vi.mock('@/utils/openNativeSetup', () => ({ openNativeSetup: () => openNativeSetup() }));

const update = vi.hoisted(() => ({ currentVersion: null as string | null }));
vi.mock('@/contexts/AppUpdateContext', () => ({ useAppUpdateOrNull: () => ({ currentVersion: update.currentVersion }) }));

import { OPEN_WHATS_NEW_EVENT, rememberUpdateNotes, resetWhatsNewForTests } from '@/components/WhatsNew/whatsNewStore';
import { GuidePage } from '../GuidePage';
import { GUIDE_SECTIONS, GUIDE_TOPICS } from '../topics';

type TopicTexts = Record<string, Record<string, string>>;

function Where() {
  const location = useLocation();
  return <p data-testid="where">{location.pathname + location.search}</p>;
}

function renderPage() {
  return render(<MemoryRouter initialEntries={['/guide?workingDir=%2Fwork%2Fapp']}><Where /><GuidePage /></MemoryRouter>);
}

const card = (id: string) => document.querySelector<HTMLElement>(`[data-guide-topic="${id}"]`)!;
const tryButton = (id: string) => within(card(id)).getByRole('button');

beforeEach(() => {
  vi.clearAllMocks();
  chat.block = null;
  harness.value = 'native';
  takePendingComposerText();
  update.currentVersion = null;
  localStorage.clear();
  resetWhatsNewForTests();
});
afterEach(cleanup);

describe('the guide\'s topics and their texts', () => {
  it('gives every topic a title, what it is for and how, and a button label and a draft exactly where its action needs one', () => {
    for (const [locale, catalog] of [['en', en], ['tr', tr]] as const) {
      const topics = catalog.topics as TopicTexts;
      for (const topic of GUIDE_TOPICS) {
        const texts = topics[topic.id];
        expect(texts, `${locale}: ${topic.id}`).toBeDefined();
        for (const key of ['title', 'body', 'how']) expect(texts[key]?.trim(), `${locale}: ${topic.id}.${key}`).toBeTruthy();
        expect(Boolean(texts.try), `${locale}: ${topic.id}.try`).toBe(topic.action !== undefined);
        expect(Boolean(texts.draft), `${locale}: ${topic.id}.draft`).toBe(topic.action?.kind === 'draft');
      }
      // A text nobody lists is a topic nobody can read.
      expect(Object.keys(topics).sort()).toEqual(GUIDE_TOPICS.map(topic => topic.id).sort());
      expect(Object.keys(catalog.sections).sort()).toEqual([...GUIDE_SECTIONS].sort());
    }
  });

  it('names no topic twice and leaves no section empty', () => {
    expect(new Set(GUIDE_TOPICS.map(topic => topic.id)).size).toBe(GUIDE_TOPICS.length);
    for (const section of GUIDE_SECTIONS) expect(GUIDE_TOPICS.some(topic => topic.section === section)).toBe(true);
  });

  it('sends the buttons of settings topics to settings pages', () => {
    for (const topic of GUIDE_TOPICS) {
      if (topic.action?.kind === 'settings') expect(topic.action.route.startsWith('settings/'), topic.id).toBe(true);
    }
  });
});

describe('the guide page', () => {
  it('draws every topic under its section, with the keys as they are bound and no placeholder left', async () => {
    renderPage();
    expect(await screen.findByRole('heading', { name: 'What do you want to do?' })).toBeInTheDocument();
    for (const topic of GUIDE_TOPICS) expect(card(topic.id), topic.id).not.toBeNull();
    for (const section of GUIDE_SECTIONS) {
      const region = screen.getByRole('region', { name: en.sections[section].title });
      expect(within(region).getAllByRole('listitem')).toHaveLength(GUIDE_TOPICS.filter(topic => topic.section === section).length);
    }
    expect(document.body.textContent).not.toContain('{{');
    expect(card('palette').textContent).toContain('Ctrl+K');
    expect(card('modes').textContent).toContain('Shift+Tab');
  });

  it('numbers the first section as a path and leaves the others unnumbered', async () => {
    renderPage();
    await screen.findByRole('heading', { name: 'What do you want to do?' });
    const start = GUIDE_TOPICS.filter(topic => topic.section === 'start');
    start.forEach((topic, index) => expect(card(topic.id).querySelector('[aria-hidden="true"]')?.textContent).toBe(String(index + 1)));
    expect(card('palette').querySelector('[aria-hidden="true"]')?.textContent).toBe('');
  });

  it('narrows the topics as the user types, keeps a step\'s number, and says when nothing matches', async () => {
    renderPage();
    const search = await screen.findByRole('searchbox', { name: 'Search the guide' });
    fireEvent.change(search, { target: { value: 'bypass' } });
    expect(card('modes')).not.toBeNull();
    expect(card('connect')).toBeNull();
    // The fourth step is still the fourth while the first three are filtered away.
    expect(card('modes').querySelector('[aria-hidden="true"]')?.textContent).toBe('4');
    expect(screen.queryByRole('region', { name: en.sections.more.title })).toBeNull();

    // Not one topic has both words: the ones with either are offered as what they are, near.
    fireEvent.change(search, { target: { value: 'bypass jira' } });
    expect(screen.getByRole('status')).toHaveTextContent(en.close);
    expect(document.querySelector('[data-guide-topic]')).not.toBeNull();

    fireEvent.change(search, { target: { value: 'zzzz' } });
    expect(screen.getByRole('status')).toHaveTextContent('Nothing in the guide matches.');
    expect(document.querySelector('[data-guide-topic]')).toBeNull();
  });

  it('puts the topic a search is about first, in one list, whatever section it is in', async () => {
    renderPage();
    const search = await screen.findByRole('searchbox', { name: 'Search the guide' });
    fireEvent.change(search, { target: { value: 'schedule' } });
    const found = [...document.querySelectorAll<HTMLElement>('[data-guide-topic]')].map(each => each.dataset.guideTopic);
    expect(found[0]).toBe(GUIDE_TOPICS.find(topic => topic.action?.kind === 'scheduled')?.id);
    expect(screen.getAllByRole('list')).toHaveLength(1);
    for (const section of GUIDE_SECTIONS) expect(screen.queryByRole('region', { name: en.sections[section].title })).toBeNull();
  });

  it('finds a topic by its words in the app\'s other language too', async () => {
    renderPage();
    const search = await screen.findByRole('searchbox', { name: 'Search the guide' });
    fireEvent.change(search, { target: { value: tr.topics.palette.title } });
    await waitFor(() => expect(document.querySelector<HTMLElement>('[data-guide-topic]')?.dataset.guideTopic).toBe('palette'));
    expect(card('palette')).toHaveTextContent(en.topics.palette.title);
    expect(screen.queryByRole('status')).toBeNull();
  });

  it('opens what each button names: a settings page, a tab, the board, the scheduled tasks, the palette', async () => {
    renderPage();
    await screen.findByRole('heading', { name: 'What do you want to do?' });

    fireEvent.click(tryButton('connect'));
    expect(openNativeSetup).toHaveBeenCalledTimes(1);
    expect(openSettingsAt).not.toHaveBeenCalled();
    fireEvent.click(tryButton('modes'));
    expect(openSettingsAt).toHaveBeenLastCalledWith(Route.SETTINGS_PERMISSIONS);
    // A topic about one setting opens the page at it.
    fireEvent.click(tryButton('mcp'));
    expect(openSettingsAt).toHaveBeenLastCalledWith(Route.SETTINGS_TOOLS, 'mcp-servers');
    fireEvent.click(tryButton('skills'));
    expect(openTeams).toHaveBeenLastCalledWith({ tab: 'skills' });
    fireEvent.click(tryButton('teams'));
    expect(openTeams).toHaveBeenLastCalledWith({ tab: 'teams' });
    fireEvent.click(tryButton('board'));
    expect(openBoard).toHaveBeenCalledTimes(1);

    const toggled = vi.fn();
    window.addEventListener(TOGGLE_COMMAND_PALETTE_EVENT, toggled);
    fireEvent.click(tryButton('palette'));
    window.removeEventListener(TOGGLE_COMMAND_PALETTE_EVENT, toggled);
    expect(toggled).toHaveBeenCalledTimes(1);

    // Last: this one leaves the page's address. (The project it keeps is read from the window's
    // own address, which a test's router does not set.)
    fireEvent.click(tryButton('scheduled'));
    expect(screen.getByTestId('where')).toHaveTextContent('/scheduled');
  });

  it('puts a draft into a new chat\'s composer for any agent, and sends nothing', async () => {
    renderPage();
    await screen.findByRole('heading', { name: 'What do you want to do?' });
    // Plain words: the new chat takes them whichever agent runs it.
    expect(chat.anyAgent).toBe(true);
    fireEvent.click(tryButton('plan'));
    expect(chat.startWith).toHaveBeenCalledTimes(1);
    expect(pendingComposerTextIsForAnyAgent()).toBe(true);
    expect(takePendingComposerText()).toBe(en.topics.plan.draft);
  });

  it('disables a draft button, with the reason, where no chat can open, and leaves the other buttons alone', async () => {
    chat.block = 'noProject';
    renderPage();
    await screen.findByRole('heading', { name: 'What do you want to do?' });
    expect(tryButton('plan')).toBeDisabled();
    expect(tryButton('plan')).toHaveAttribute('title', 'Not available until the app has connected.');
    expect(tryButton('connect')).toBeEnabled();
  });

  it('offers what is new only while the running version has the notes of its update', async () => {
    const first = renderPage();
    await screen.findByRole('heading', { name: 'What do you want to do?' });
    expect(screen.queryByRole('button', { name: /What's new/ })).toBeNull();
    first.unmount();

    rememberUpdateNotes({ version: '0.14.0', notes: '- Faster start.' });
    update.currentVersion = '0.13.0';
    const older = renderPage();
    await screen.findByRole('heading', { name: 'What do you want to do?' });
    expect(screen.queryByRole('button', { name: /What's new/ })).toBeNull();
    older.unmount();

    update.currentVersion = '0.14.0';
    renderPage();
    const asked = vi.fn();
    window.addEventListener(OPEN_WHATS_NEW_EVENT, asked);
    fireEvent.click(await screen.findByRole('button', { name: "What's new in 0.14.0" }));
    window.removeEventListener(OPEN_WHATS_NEW_EVENT, asked);
    expect(asked).toHaveBeenCalledTimes(1);
  });

  it('connects the agent new chats start on: the setup for the built-in one, Settings for another', async () => {
    harness.value = 'claude';
    const first = renderPage();
    await screen.findByRole('heading', { name: 'What do you want to do?' });
    fireEvent.click(tryButton('connect'));
    expect(openSettingsAt).toHaveBeenLastCalledWith(Route.SETTINGS_MODEL);
    expect(openNativeSetup).not.toHaveBeenCalled();
    first.unmount();

    // A settings file that names no agent starts new chats on the built-in one.
    harness.value = undefined;
    renderPage();
    await screen.findByRole('heading', { name: 'What do you want to do?' });
    fireEvent.click(tryButton('connect'));
    expect(openNativeSetup).toHaveBeenCalledTimes(1);
  });

  it('has no button on a topic that lives inside a chat', async () => {
    renderPage();
    await screen.findByRole('heading', { name: 'What do you want to do?' });
    expect(within(card('review')).queryByRole('button')).toBeNull();
  });
});
