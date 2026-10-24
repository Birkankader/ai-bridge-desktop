import { useTranslation } from '@/i18n';
import { McpServerStatus } from '@/shared';

interface Props {
  status: McpServerStatus | string;
}

type StatusLabelKey =
  | 'mcpModal.status.connected'
  | 'mcpModal.status.failed'
  | 'mcpModal.status.needsAuth'
  | 'mcpModal.status.connecting'
  | 'mcpModal.status.disabled';

interface BadgeConfig {
  labelKey: StatusLabelKey;
  icon: string;
  pill: string | null;
}

const STATUS_CONFIG: Record<string, BadgeConfig> = {
  [McpServerStatus.CONNECTED]: {
    labelKey: 'mcpModal.status.connected',
    icon: '✓',
    pill: 'bg-green-600 text-white',
  },
  [McpServerStatus.FAILED]: {
    labelKey: 'mcpModal.status.failed',
    icon: '✕',
    pill: 'bg-red-600 text-white',
  },
  [McpServerStatus.NEEDS_AUTH]: {
    labelKey: 'mcpModal.status.needsAuth',
    icon: '!',
    pill: 'bg-yellow-500 text-white',
  },
  [McpServerStatus.PENDING]: {
    labelKey: 'mcpModal.status.connecting',
    icon: '○',
    pill: null,
  },
  [McpServerStatus.DISABLED]: {
    labelKey: 'mcpModal.status.disabled',
    icon: '○',
    pill: null,
  },
};

export function McpStatusBadge(props: Props) {
  const { status } = props;
  const { t } = useTranslation('common');
  const known: BadgeConfig | undefined = STATUS_CONFIG[status];
  // An unknown status (a newer CLI) still shows what the CLI reported.
  const cfg = known ?? { icon: '○', pill: null };
  const label = known ? t(known.labelKey) : status;

  return (
    <span data-status={status} className={`workbench-mcp-status inline-flex items-center gap-1 text-sm font-medium px-2.5 py-1.5 rounded-md flex-shrink-0 ${cfg.pill || ''}`}>
      <span className="leading-none">{cfg.icon}</span>
      {label}
    </span>
  );
}
