import { ChatBubbleLeftRightIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { ApprovalPanel } from '../ApprovalPanel';
import type { PendingPermission } from '../../../hooks/usePendingPermissions';

/**
 * The built-in agent thinks the message has nothing to do with this chat and asks whether to start
 * it in a new one. "New chat" moves the message as the user wrote it; "Continue here", Escape and
 * closing the card keep it in this chat, where the turn goes on.
 */
export function NewChatOfferCard({ permission, onMove, onStay }: {
  permission: PendingPermission;
  onMove: () => void | Promise<boolean>;
  onStay: () => void | Promise<boolean>;
}) {
  const { t } = useTranslation('chat');
  const preview = permission.nativePreview && typeof permission.nativePreview === 'object'
    ? permission.nativePreview as Record<string, unknown> : {};
  const title = String(preview.title ?? permission.input.title ?? '');
  const content = typeof preview.content === 'string' ? preview.content : '';
  const attachments = typeof preview.attachments === 'number' ? preview.attachments : 0;

  return (
    <ApprovalPanel
      busy={permission.status === 'sending'}
      error={permission.error}
      title={t('native.newChatOffer.title')}
      icon={<ChatBubbleLeftRightIcon />}
      subtitle={title || undefined}
      notice={t('native.newChatOffer.note')}
      preview={content || attachments > 0 ? (
        <div data-new-chat-offer className="space-y-1">
          {content && (
            <blockquote className="m-0 max-h-40 overflow-y-auto whitespace-pre-wrap break-words border-s-2 border-border-default ps-3 text-[0.9615rem] text-text-secondary">
              {content}
            </blockquote>
          )}
          {attachments > 0 && (
            <p className="m-0 text-xs text-text-secondary">{t('native.newChatOffer.attachments', { count: attachments })}</p>
          )}
        </div>
      ) : undefined}
      options={[
        { key: 'move', label: t('native.newChatOffer.move') },
        { key: 'stay', label: t('native.newChatOffer.stay') },
      ]}
      onOptionSelect={(index) => { void (index === 0 ? onMove() : onStay()); }}
      onCancel={() => { void onStay(); }}
    />
  );
}
