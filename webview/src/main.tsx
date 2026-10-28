import 'reflect-metadata';
import i18n, { i18nReady } from './i18n/config';
import { installPageLifecycle } from './api/bridge/pageLifecycle';
import { initLogForwarder } from './api/logging';
import { installGlobalErrorHooks } from './api/errorReporting';
import { StrictMode, Suspense } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import { NotInTauriNotice } from './NotInTauriNotice';
import './theme/fonts.css';
import './index.css';
import './theme/modern-technical.css';
import './styles/workbench.css';
import {isDesktop, isMobile} from "@/config/environment.ts";
import { MOBILE_BASE_ZOOM } from "@/utils/zoom";
import { installStartupDiagnostics, markStartup } from './performance/startupDiagnostics';

const removeStartupDiagnostics = installStartupDiagnostics();
markStartup('module-ready');
if (import.meta.hot) import.meta.hot.dispose(removeStartupDiagnostics);

function startApp(): void {
  // Initialize as early as possible so early logs are captured too
  initLogForwarder();
  const removePageLifecycle = installPageLifecycle();
  if (import.meta.hot) import.meta.hot.dispose(removePageLifecycle);

  // Register, once, the global hooks that funnel runtime errors / unhandled promise rejections into the single reporting path
  // (the global half of the frontend error boundary model). React render errors are handled by ErrorBoundary.
  installGlobalErrorHooks();

  // Detect mobile devices and scale up the zoom level for better readability.
  // SettingsContext later re-applies this as the BASE that the user's own zoom
  // (CmdOrCtrl +/-) multiplies into, so the two never overwrite each other.
  if (isMobile()) {
    document.documentElement.style.zoom = String(MOBILE_BASE_ZOOM);

    // CSS zoom makes content larger than viewport, causing the browser to
    // force-scroll the html element when the virtual keyboard opens.
    // This keeps fixed-positioned elements (header, input) in place.
    if (window.visualViewport) {
      window.visualViewport.addEventListener('resize', () => {
        document.documentElement.scrollTop = 0;
        document.body.scrollTop = 0;
      });
      window.visualViewport.addEventListener('scroll', () => {
        document.documentElement.scrollTop = 0;
        document.body.scrollTop = 0;
      });
    }
  }

  void i18nReady.then(() => createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <Suspense fallback={<div role="status" className="flex h-screen items-center justify-center text-text-secondary">{i18n.t('common:loading')}</div>}>
      <App />
      </Suspense>
    </StrictMode>
  ));
}

// The app talks to its host over Tauri IPC and to nothing else. A page that Tauri does not host (a
// plain browser tab) has no host: it gets one static message, and no log forwarder, no connection and
// no app are started.
if (isDesktop()) {
  startApp();
} else {
  createRoot(document.getElementById('root')!).render(<NotInTauriNotice />);
}
