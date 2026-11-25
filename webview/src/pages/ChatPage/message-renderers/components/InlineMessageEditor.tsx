import { useEffect, useRef, useState } from 'react';
import { useTranslation } from '@/i18n';
import { Button } from '@/components/Button';

interface Props {
  initialText: string;
  onSend: (text: string) => void;
  onCancel: () => void;
}

/**
 * The user bubble of the built-in chat's last send turned into an editor (Edit and resend). Send runs
 * the same flow as Regenerate with the edited text; the send's attachments are kept and cannot be
 * changed here. Ctrl or Cmd with Enter sends and Escape cancels.
 */
export function InlineMessageEditor({ initialText, onSend, onCancel }: Props) {
  const { t } = useTranslation('chat');
  const [text, setText] = useState(initialText);
  const area = useRef<HTMLTextAreaElement>(null);
  const canSend = text.trim() !== '';

  // Autosized to its text, and focused with the caret at the end.
  useEffect(() => {
    const element = area.current;
    if (!element) return;
    element.style.height = 'auto';
    element.style.height = `${element.scrollHeight}px`;
  }, [text]);
  useEffect(() => {
    const element = area.current;
    if (!element) return;
    element.focus();
    element.setSelectionRange(element.value.length, element.value.length);
    // When the editor goes away focus would fall to the page; it goes back to the bubble's own menu button.
    const menuButton = element.closest('.workbench-user-send')?.querySelector<HTMLElement>('button[aria-haspopup="menu"]');
    return () => {
      const active = document.activeElement;
      if (menuButton?.isConnected && (!active || active === document.body)) menuButton.focus();
    };
  }, []);

  return (
    <div className="w-full min-w-0 space-y-2 sm:min-w-[18rem] rounded-lg border border-border-default bg-surface-raised p-2">
      <textarea
        ref={area}
        value={text}
        rows={1}
        aria-label={t('editLast.label')}
        onChange={event => setText(event.target.value)}
        onKeyDown={event => {
          // An Escape or Enter that only works the input method's candidate list is not ours.
          if (event.nativeEvent.isComposing || event.keyCode === 229) return;
          if (event.key === 'Escape') {
            event.preventDefault();
            onCancel();
          } else if (event.key === 'Enter' && (event.ctrlKey || event.metaKey) && canSend) {
            event.preventDefault();
            onSend(text);
          }
        }}
        className="block max-h-[40vh] w-full resize-none overflow-auto bg-transparent text-heading leading-[1.55] text-text-primary outline-none"
      />
      <p className="m-0 text-xs text-text-secondary">{t('editLast.hint')}</p>
      <div className="flex justify-end gap-2">
        <Button variant="line" onClick={onCancel}>{t('editLast.cancel')}</Button>
        <Button variant="primary" disabled={!canSend} onClick={() => onSend(text)}>
          {t('editLast.send')}
        </Button>
      </div>
    </div>
  );
}
