import { useRef } from 'react';
import { XMarkIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { Dialog } from '../Dialog';
import { Button } from '@/components/Button';

interface Props {
  title: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  variant?: 'default' | 'danger';
  /**
   * Closing without answering, when that is a distinct outcome from cancelling.
   *
   * By default Escape and a backdrop click route to `onCancel`, which is right
   * while cancelling means "never mind". Pass this where the two buttons are a
   * question and "no" is itself a recorded answer: leaving without choosing then
   * has to mean "not now", not "no". Escape, the backdrop and a close button —
   * which only appears when this is set — all land here instead.
   */
  onDismiss?: () => void;
  onConfirm: () => void;
  onCancel: () => void;
}

export function ConfirmDialog(props: Props) {
  const { t } = useTranslation('common');
  const {
    title,
    message,
    confirmLabel = t('confirmDialog.confirm'),
    cancelLabel = t('confirmDialog.cancel'),
    variant = 'default',
    onDismiss,
    onConfirm,
    onCancel,
  } = props;

  // Where the caller distinguishes the two, leaving without answering is a
  // dismissal; otherwise it stays what it has always been — a cancel.
  const close = onDismiss ?? onCancel;

  const confirmButtonRef = useRef<HTMLButtonElement>(null);
  const cancelButtonRef = useRef<HTMLButtonElement>(null);
  // Focus lands inside the dialog so Enter answers it, not the chat input behind it.
  // A destructive question starts on Cancel, so a reflexive Enter keeps what it was
  // about to delete; the user reaches the destructive button on purpose.
  const initialFocus = variant === 'danger' ? cancelButtonRef : confirmButtonRef;

  return (
    <Dialog label={title} onClose={close} initialFocus={initialFocus}
      backdropTestId="confirm-dialog-backdrop"
      className="relative bg-surface-raised border border-border-default rounded-xl shadow-2xl w-full max-w-md p-6 flex flex-col gap-4 overflow-y-auto">
          {/* Only where leaving without answering is its own outcome. A plain
              confirmation has no need of it — Cancel already says that. */}
          {onDismiss && (
            <button
              type="button"
              onClick={onDismiss}
              aria-label={t('confirmDialog.close')}
              title={t('confirmDialog.close')}
              className="absolute right-3 top-3 rounded p-1 text-text-tertiary hover:text-text-primary hover:bg-surface-tooltip transition-colors"
            >
              <XMarkIcon className="h-4 w-4" />
            </button>
          )}
          <h2 className="text-md font-semibold text-text-primary pr-6">{title}</h2>
          {/* pre-line so a message can break itself into paragraphs. Callers
              write plain strings, and without this a `\n\n` collapses into a
              space — one wall of text where two were intended. */}
          <p className="text-sm text-text-secondary whitespace-pre-line">{message}</p>
          <div className="flex justify-end gap-2 mt-2">
            <Button variant="quiet" size="lg" ref={cancelButtonRef} onClick={onCancel}>
              {cancelLabel}
            </Button>
            <Button variant={variant === 'danger' ? 'danger' : 'primary'} size="lg" ref={confirmButtonRef} onClick={onConfirm}>
              {confirmLabel}
            </Button>
          </div>
    </Dialog>
  );
}
