import { useEffect, useRef, useState } from 'react';
import { EllipsisVerticalIcon, Cog6ToothIcon, ClockIcon, QueueListIcon, CpuChipIcon, ServerStackIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { Route } from '@/router';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { useWorkflowState } from '@/contexts/WorkflowStateContext';
import { useScheduledMessages } from '@/contexts/ScheduledMessagesContext';
import { OPEN_MCP_MODAL_EVENT } from '@/commandPalette/sections/customize/items';
import { OPEN_RUNTIME_RESOURCES_EVENT, RuntimeResourcesButton } from '@/components/RuntimeResources';
import { useRuntimeLabels } from '@/components/RuntimeResources/labels';

export function OverflowMenu() {
  const { t } = useTranslation('chat');
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const workflows = useWorkflowState();
  const scheduled = useScheduledMessages();
  const runtime = useRuntimeLabels();
  const items = [
    { label: t('sessionHeader.dock.items.settings'), icon: Cog6ToothIcon, run: () => { void openSettingsAt(Route.SETTINGS_GENERAL); } },
    { label: t('sessionHeader.backgroundTasks.title'), icon: QueueListIcon, run: () => workflows.openPanel() },
    { label: t('scheduledMessages.title'), icon: ClockIcon, run: () => scheduled.openPanel() },
    { label: runtime.title, icon: CpuChipIcon, run: () => window.dispatchEvent(new CustomEvent(OPEN_RUNTIME_RESOURCES_EVENT)) },
    { label: t('commandPalette:customize.mcpServers'), icon: ServerStackIcon, run: () => window.dispatchEvent(new CustomEvent(OPEN_MCP_MODAL_EVENT)) },
  ];
  useEffect(() => {
    if (!open) return;
    ref.current?.querySelector<HTMLButtonElement>('[role="menuitem"]')?.focus();
    const dismiss = (event: MouseEvent) => {
      if (!ref.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener('mousedown', dismiss);
    return () => document.removeEventListener('mousedown', dismiss);
  }, [open]);

  return <>
    <div className="relative flex-shrink-0" ref={ref} onKeyDown={event => {
      if (!open) return;
      if (event.key === 'Escape') {
        event.preventDefault(); event.stopPropagation(); setOpen(false); trigger.current?.focus();
      } else if (['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) {
        event.preventDefault();
        const buttons = Array.from(ref.current?.querySelectorAll<HTMLButtonElement>('[role="menuitem"]') ?? []);
        const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
        const next = event.key === 'Home' ? 0 : event.key === 'End' ? buttons.length - 1 : (current + (event.key === 'ArrowDown' ? 1 : -1) + buttons.length) % buttons.length;
        buttons[next]?.focus();
      } else if (event.key === 'Tab') setOpen(false);
    }}>
      <button ref={trigger} type="button" onClick={() => setOpen(value => !value)}
        className="p-1 rounded text-text-secondary hover:text-text-primary hover:bg-surface-hover"
        title={t('sessionHeader.dock.overflowTitle')} aria-label={t('sessionHeader.dock.overflowTitle')}
        aria-haspopup="menu" aria-expanded={open}>
        <EllipsisVerticalIcon className="w-5 h-5" />
      </button>
      {open && <div role="menu" aria-label={t('sessionHeader.dock.overflowTitle')}
        className="absolute end-0 top-full mt-2 w-60 max-w-[calc(100vw-24px)] p-1 bg-surface-raised border border-border-default rounded-md shadow-xl z-50">
        {items.map(({ label, icon: Icon, run }) => <button key={label} type="button" role="menuitem"
          className="w-full flex items-center gap-3 rounded px-3 py-2 text-start text-xs text-text-secondary hover:bg-surface-hover focus-visible:bg-surface-hover focus-visible:outline-none"
          onClick={() => { setOpen(false); trigger.current?.focus(); run(); }}>
          <Icon className="w-4 h-4 shrink-0" /><span>{label}</span>
        </button>)}
      </div>}
    </div>
    <RuntimeResourcesButton hiddenTrigger />
  </>;
}
