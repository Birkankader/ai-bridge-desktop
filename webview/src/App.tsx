import { useEffect, type ComponentProps } from 'react';
import { Routes, Route, Navigate, useLocation } from 'react-router-dom';
import { Toaster } from 'react-hot-toast';
import { AppProviders } from './contexts';
import { I18nLocaleSync } from './i18n/I18nLocaleSync';
import { ChatPage } from './pages/ChatPage';
import { ProjectSelectorPage } from './pages/ProjectSelectorPage';
import { AppShell } from './components/AppShell';
import { createDeferredView } from './components/DeferredView';
import type { DiffPage as DiffPageView } from './pages/DiffPage';
import { ErrorBoundary } from './components/ErrorBoundary';
import { useKeyboardShortcuts } from './hooks/useKeyboardShortcuts';
import { useZoomControls } from './hooks/useZoomControls';
import { useCaretBoundaryKeys } from './hooks/useCaretBoundaryKeys';
import { ZoomIndicator } from './components/ZoomIndicator';
import { ContextMenuHost } from './components/ContextMenu/ContextMenuHost';
import { NativeSetupHost } from './components/NativeSetup/NativeSetupDialog';
import { usePanelFocusReporter } from './hooks/usePanelFocusReporter';
import { useSettingsNavigation } from './hooks/useSettingsNavigation';
import { useTeamsNavigation } from './hooks/useTeamsNavigation';
import { useBoardNavigation } from './hooks/useBoardNavigation';
import { useGuideNavigation } from './hooks/useGuideNavigation';
import { useOfficeNavigation } from './hooks/useOfficeNavigation';
import { isDev } from './config/environment';
import { SETTINGS_REDIRECTS, SETTINGS_REDIRECT_SETTING, ROUTE_META, type Route as AppRoute } from './router/routes';
import { useWindowChrome } from './hooks/useWindowChrome';
import { useWindowDrag } from './hooks/useWindowDrag';
import { useWindowTheme } from './hooks/useWindowTheme';
import { useWindowReady } from './hooks/useWindowReady';
import { useTerminalOutput } from './pages/ChatPage/panels/terminalStore';
import { installBrowserGuards } from './utils/browserGuard';
import { installTooltipLayer } from './utils/tooltipLayer';
import 'katex/dist/katex.min.css';

// Chat is the first-use path. Settings and its editors load only when requested.
const SettingsPage = createDeferredView<Record<string, never>>(() => import('./pages/SettingsPage').then(module => ({ default: module.SettingsPage })));
const TeamsPage = createDeferredView<Record<string, never>>(() => import('./pages/TeamsPage').then(module => ({ default: module.TeamsPage })));
const ScheduledTasksPage = createDeferredView<Record<string, never>>(() => import('./pages/ScheduledTasksPage').then(module => ({ default: module.ScheduledTasksPage })));
const BoardPage = createDeferredView<Record<string, never>>(() => import('./pages/BoardPage').then(module => ({ default: module.BoardPage })));
const GuidePage = createDeferredView<Record<string, never>>(() => import('./pages/GuidePage').then(module => ({ default: module.GuidePage })));
const OfficePage = createDeferredView<Record<string, never>>(() => import('./pages/OfficePage').then(module => ({ default: module.OfficePage })));
const MailPage = createDeferredView<Record<string, never>>(() => import('./pages/MailPage').then(module => ({ default: module.MailPage })));
const SystemDictationPage = createDeferredView<Record<string, never>>(() => import('./pages/SystemDictationPage').then(module => ({ default: module.SystemDictationPage })));
const VoiceCardPage = createDeferredView<Record<string, never>>(() => import('./pages/VoiceControlPage/VoiceCardPage').then(module => ({ default: module.VoiceCardPage })));
const VoiceControlPage = createDeferredView<Record<string, never>>(() => import('./pages/VoiceControlPage').then(module => ({ default: module.VoiceControlPage })));
const DiffPage = createDeferredView<ComponentProps<typeof DiffPageView>>(() => import('./pages/DiffPage').then(module => ({ default: module.DiffPage })));

function AppContent() {
  useKeyboardShortcuts();
  // CmdOrCtrl +/-/0 and CmdOrCtrl + wheel scale the whole UI (issue #169).
  useZoomControls();
  // Cmd+Arrow moves the caret to the line's or text's edge in every text field.
  useCaretBoundaryKeys();
  // Tell the host which window is active so window-scoped pushes route here.
  usePanelFocusReporter();
  // Lets non-React callers (toasts, palette items) open settings, and Ctrl+,
  // leave them again.
  useSettingsNavigation();
  useTeamsNavigation();
  useBoardNavigation();
  useGuideNavigation();
  useOfficeNavigation();
  // One title bar: the window's own buttons and its drag area, when the host
  // says the OS draws no frame (Windows). The palette follows the UI, and the
  // window stays hidden until this page has painted.
  const windowChrome = useWindowChrome();
  useWindowDrag(windowChrome?.decorated === false);
  useWindowTheme();
  useWindowReady();
  // The user's shells print on behind every page.
  useTerminalOutput();
  // No browser keys, no browser focus ring on a mouse press, no navigation from
  // a dropped file.
  useEffect(() => installBrowserGuards(), []);
  // Every `title` is drawn as the theme's tooltip, not the web view's own box.
  useEffect(() => installTooltipLayer(), []);
  const location = useLocation();

  return (
    <>
      <I18nLocaleSync />
      <ZoomIndicator />
      <ContextMenuHost />
      {/* The setup of the built-in agent as a dialog, for the first screen and the Guide. */}
      <NativeSetupHost />
      {isDev() && <div className="fixed w-full top-0 border-t-2 border-t-fuchsia-500 z-50" />}
      <Routes location={location}>
        {/* The chat screens share one shell: the session rail beside whichever of
            these is showing. The project selector is the shell's empty state. */}
        <Route element={<AppShell />}>
          <Route path="/" element={<ProjectSelectorPage />} />
          <Route path="/sessions/new" element={<ChatPage />} />
          <Route path="/sessions/:current_session_id" element={<ChatPage />} />
          {/* Settings pages retired in favour of the current ones: a
              restored window or an old link lands on the page that holds the
              rows it asked for, keeping its project and workspace query. */}
          {Object.entries(SETTINGS_REDIRECTS as Record<AppRoute, AppRoute>).map(([from, to]) => (
            <Route
              key={from}
              path={ROUTE_META[from as AppRoute].path}
              element={
                <Navigate
                  to={`${ROUTE_META[to].path}${location.search}`}
                  state={{ settingId: SETTINGS_REDIRECT_SETTING[from as AppRoute], ...location.state }}
                  replace
                />
              }
            />
          ))}
          {/* Settings are a page of the shell: its main area, with the rail beside it. */}
          <Route path="/settings/*" element={<SettingsPage />} />
          {/* The Teams area: its three tabs (Teams, Agents, Skills) and their editors are one
              page with one header, so moving between them keeps the tab row in place. */}
          <Route path="/teams/*" element={<TeamsPage />} />
          <Route path="/agents/*" element={<TeamsPage />} />
          <Route path="/skills/*" element={<TeamsPage />} />
          {/* The Jira board: the user's issues in columns, global like the Teams area. */}
          <Route path="/board" element={<BoardPage />} />
          {/* Scheduled tasks: prompts on a timer, each in a chat of its own. Global too. */}
          <Route path="/scheduled" element={<ScheduledTasksPage />} />
          {/* The guide: what the app can do, by the job to be done. Global too. */}
          <Route path="/guide" element={<GuidePage />} />
          {/* The office: the room of everyone on the office server, and the leaderboard. Global too. */}
          <Route path="/office" element={<OfficePage />} />
          {/* The mail: the user's Outlook inbox summed up, and what waits for an answer. Global too. */}
          <Route path="/mail" element={<MailPage />} />
        </Route>
        {/* Its own window, so it sits beside the chat rather than inside it — see DiffPage. */}
        <Route path="/diff/:tool_use_id" element={<DiffPage />} />
        {/* The dictation window of Ctrl+Alt+Space: listens and types into the focused program. */}
        <Route path="/dictation" element={<SystemDictationPage />} />
        {/* The voice control bar: a small window over every program. */}
        <Route path="/voice-control" element={<VoiceControlPage />} />
        <Route path="/voice-card" element={<VoiceCardPage />} />
        <Route path="/settings" element={<Navigate to="/settings/model" replace />} />
        <Route path="/switch-account" element={<Navigate to={"/settings/model" + location.search} state={{ ...location.state, agent: 'claude' }} replace />} />
        <Route path="*" element={<Navigate to="/sessions/new" replace />} />
      </Routes>

      <Toaster
        position="top-center"
        containerStyle={{ top: 40 }}
        toastOptions={{
          style: {
            background: 'var(--surface-overlay)',
            color: 'var(--text-primary)',
            border: '1px solid var(--border-default)',
            borderRadius: '12px',
            boxShadow: 'var(--shadow-lg), var(--edge-light)',
            fontSize: 'var(--font-label)',
            padding: '10px 14px',
          },
          success: {
            iconTheme: {
              primary: 'var(--state-success-fg)',
              secondary: 'var(--surface-raised)',
            },
          },
        }}
      />
    </>
  );
}

function App() {
  return (
    <ErrorBoundary>
      <AppProviders>
        <AppContent />
      </AppProviders>
    </ErrorBoundary>
  );
}

export default App;
