import { CpuChipIcon } from '@heroicons/react/24/outline';
import { OPEN_RUNTIME_RESOURCES_EVENT } from '@/components/RuntimeResources';
import { useRuntimeLabels } from '@/components/RuntimeResources/labels';

/**
 * Opens the resources drawer. The drawer itself is mounted once, by the ⋮ menu,
 * and listens for this event — so the dock icon and the menu row open the same
 * drawer instead of each keeping one of its own.
 */
export function openRuntimeResources() {
  window.dispatchEvent(new CustomEvent(OPEN_RUNTIME_RESOURCES_EVENT));
}

export function RuntimeResourcesDockButton() {
  const { title } = useRuntimeLabels();

  return (
    <button
      type="button"
      onClick={openRuntimeResources}
      className="p-1 rounded transition-colors text-text-secondary hover:text-text-primary hover:bg-surface-hover"
      title={title}
      aria-label={title}
    >
      <CpuChipIcon className="w-5 h-5" />
    </button>
  );
}
