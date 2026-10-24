import { settingsGroupForRoute } from '@/router/routes';
import { useState, type ReactNode } from 'react';
import { SettingsHeader } from './SettingsHeader';
import { SettingsSidebar } from './SettingsSidebar';
import { ScopeTabs } from './ScopeTabs';
import { useRouter, ROUTE_META, Route } from '@/router';
import { isMobile } from '@/config/environment';
import { SettingsSearchProvider } from './SettingsSearch';

interface SettingsLayoutProps {
  children: ReactNode;
}

export function SettingsLayout({ children }: SettingsLayoutProps) {
  const { route } = useRouter();
  const meta = ROUTE_META[settingsGroupForRoute(route)];
  const showScopeTabs = meta?.scopeSupport === 'both' && settingsGroupForRoute(route) !== Route.SETTINGS_CLI;

  // On mobile the sidebar collapses into a hamburger-toggled drawer, closed by default.
  const mobile = isMobile();
  const [sidebarOpen, setSidebarOpen] = useState(false);

  return (
    <div className="workbench-settings flex flex-col h-full bg-surface-base">
      <SettingsHeader onToggleSidebar={mobile ? () => setSidebarOpen((o) => !o) : undefined} />
      <SettingsSearchProvider>
      <div className="workbench-settings-body flex flex-1 overflow-hidden relative">
        <SettingsSidebar
          isDrawer={mobile}
          open={sidebarOpen}
          onNavigate={() => setSidebarOpen(false)}
        />
        {mobile && sidebarOpen && (
          <div
            className="absolute inset-0 z-10 bg-black/40"
            onClick={() => setSidebarOpen(false)}
          />
        )}
        <main className="workbench-settings-main flex-1 min-w-0 overflow-y-auto">
          {showScopeTabs && <ScopeTabs />}
          <div className="workbench-settings-content p-3 xs:p-6">
            {children}
          </div>
        </main>
      </div>
      </SettingsSearchProvider>
    </div>
  );
}
