import { type ReactNode } from 'react';
import { Dialog } from '../Dialog';
import { XMarkIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';

export function ConversationDialog({ title, children, onClose, sidePanel = false }: { title: string; children: ReactNode; onClose: () => void; sidePanel?: boolean }) {
  const { t } = useTranslation('aibridge');
  return (
    <Dialog label={title} onClose={onClose} className={`${sidePanel ? 'fixed end-0 top-0 bottom-0 h-screen !max-h-screen w-[24rem] max-w-[92vw]' : 'max-h-[85vh] w-full max-w-2xl rounded-xl'} flex flex-col overflow-hidden border border-border-default bg-surface-raised text-text-primary shadow-xl`}>
        <div className="flex shrink-0 items-center justify-between border-b border-border-subtle px-4 py-3">
          <h2 className="text-sm font-semibold">{title}</h2>
          <button type="button" onClick={onClose} aria-label={t('conversationTools.close', { defaultValue: 'Close' })} className="rounded p-1 text-text-secondary hover:bg-surface-overlay"><XMarkIcon className="h-4 w-4" /></button>
        </div>
        {children}
    </Dialog>
  );
}
