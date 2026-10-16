import { ComputerDesktopIcon, GlobeAltIcon } from '@heroicons/react/24/outline';
import type { ComponentType, SVGProps } from 'react';
import { useTranslation } from '@/i18n';

/**
 * Session scope tabs. Corresponds to the Local/Web toggle in Cursor's left panel.
 * Web sessions (cloud agents) aren't in the product yet, so only Local is populated with data.
 */
export enum SessionScope {
  Local = 'local',
  Web = 'web',
}

interface Props {
  scope: SessionScope;
  onScopeChange: (scope: SessionScope) => void;
}

const TABS: { scope: SessionScope; labelKey: string; Icon: ComponentType<SVGProps<SVGSVGElement>> }[] = [
  { scope: SessionScope.Local, labelKey: 'scope.local', Icon: ComputerDesktopIcon },
  { scope: SessionScope.Web, labelKey: 'scope.web', Icon: GlobeAltIcon },
];

export function ScopeTabs(props: Props) {
  const { scope, onScopeChange } = props;
  const { t } = useTranslation('sessionPanel');

  return (
    <div className="flex gap-1 p-0.5 bg-surface-overlay rounded">
      {TABS.map((tab) => (
        <button
          key={tab.scope}
          onClick={() => onScopeChange(tab.scope)}
          className={`flex-1 flex items-center justify-center gap-1.5 px-2 py-1.5 text-sm rounded transition-colors ${
            scope === tab.scope
              ? 'bg-surface-raised text-text-primary'
              : 'text-text-tertiary hover:text-text-secondary'
          }`}
        >
          <tab.Icon className="w-4 h-4" />
          {t(tab.labelKey)}
        </button>
      ))}
    </div>
  );
}
