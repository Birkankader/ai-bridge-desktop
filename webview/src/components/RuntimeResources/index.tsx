import { lazy, Suspense, useState, useEffect } from 'react';
import { CpuChipIcon } from '@heroicons/react/24/outline';
import { useRuntimeLabels } from './labels';

const ResourceDrawer = lazy(() => import('./ResourceDrawer'));

export const OPEN_RUNTIME_RESOURCES_EVENT = 'open-runtime-resources';

export function RuntimeResourcesButton({ hiddenTrigger = false }: { hiddenTrigger?: boolean } = {}) {
  const [open, setOpen] = useState(false);
  const labels = useRuntimeLabels();
  useEffect(() => {
    const show = () => setOpen(true);
    window.addEventListener(OPEN_RUNTIME_RESOURCES_EVENT, show);
    return () => window.removeEventListener(OPEN_RUNTIME_RESOURCES_EVENT, show);
  }, []);
  return <>
    {!hiddenTrigger && <button type="button" title={labels.title} aria-label={labels.title} aria-expanded={open}
      className="p-1 rounded text-text-secondary hover:text-text-primary hover:bg-surface-hover"
      onClick={() => setOpen(true)}><CpuChipIcon className="w-5 h-5" /></button>}
    {open && <Suspense fallback={null}><ResourceDrawer onClose={() => setOpen(false)} /></Suspense>}
  </>;
}
