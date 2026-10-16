import { ExclamationCircleIcon, XMarkIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';

interface Props {
    error: Error;
    onDismiss?: () => void;
}

/** Titles for the backend's process-level failures, which otherwise read as raw enum names. */
const SERVICE_ERROR_TITLES: Partial<Record<string, string>> = {
    [MessageType.CLI_EXIT_ERROR]: 'serviceError.cliExit',
    [MessageType.SPAWN_ERROR]: 'serviceError.spawn',
};

/** `Service error: TYPE - message` / `Service error: message` → a title and the original text. */
function describe(message: string): { titleKey?: string; detail: string } {
    const match = /^Service error: (?:([A-Z_]+) - )?([\s\S]*)$/.exec(message);
    if (!match) return { detail: message };
    const [, type, detail] = match;
    return { titleKey: type ? SERVICE_ERROR_TITLES[type] : undefined, detail };
}

export const DefaultErrorBanner = (props: Props) => {
    const { error, onDismiss } = props;
    const { t } = useTranslation('chat');
    const { titleKey, detail } = describe(error.message);

    return (
        <div role="alert" className="mx-4 my-2 flex items-start gap-2 px-3 py-2 rounded-md bg-state-error-bg border border-state-error-border text-state-error-fg text-xs">
            <ExclamationCircleIcon className="h-4 w-4 shrink-0 mt-px" aria-hidden="true" />
            <div className="min-w-0 flex-1 max-h-32 overflow-y-auto break-words">
                {titleKey && <p className="font-medium">{t(titleKey)}</p>}
                <p className="whitespace-pre-wrap">{detail}</p>
            </div>
            {onDismiss && (
                <button type="button" onClick={onDismiss} aria-label={t('serviceError.dismiss')} title={t('serviceError.dismiss')}
                    className="shrink-0 rounded p-0.5 opacity-70 hover:opacity-100 hover:bg-state-error-border/30">
                    <XMarkIcon className="h-3.5 w-3.5" />
                </button>
            )}
        </div>
    );
};
