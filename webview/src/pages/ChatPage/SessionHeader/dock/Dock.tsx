import { getDockItem } from './registry';
import { useDockLayout } from './useDockLayout';
import { useEngineCapabilities } from '@/hooks/useEngineCapabilities';

/**
 * The icons the user chose to keep outside the ⋮ menu, in their chosen order.
 *
 * Each item renders its own `DockView`, which owns its live state and may render
 * nothing at all — no reservations, no background tasks yet. That keeps the
 * existing behaviour where an icon simply is not there until it has something
 * to say, and it is why this component holds no per-item logic.
 */
export function Dock() {
  const { layout } = useDockLayout();
  const visible = new Set(layout.visible);
  const capabilities = useEngineCapabilities();

  return (
    <>
      {layout.order
        .filter((id) => visible.has(id) && (capabilities.mcp || id !== 'mcpServers'))
        .map((id) => {
          const item = getDockItem(id);
          if (!item) return null;
          return <item.DockView key={id} />;
        })}
    </>
  );
}
