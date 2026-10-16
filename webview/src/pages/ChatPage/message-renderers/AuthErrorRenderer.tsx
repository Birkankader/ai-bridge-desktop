import { LoadedMessageDto, getTextContent } from '../../../types';
import { LoginCta } from '../LoginCta';

interface Props {
  message: LoadedMessageDto;
}

/** Preserve the actual API failure; an account status check cannot resolve it. */
export function AuthErrorRenderer({ message }: Props) {
  return (
    <div className="group pt-2 pb-4 px-6">
      <div className="flex items-center gap-3 flex-wrap text-text-primary text-[1rem] leading-relaxed">
        {/* Counted as a message like any other bullet — see `ToolWrapper`. */}
        <span data-message-bullet className="text-state-error-fg mt-[1px] text-[0.6923rem]">●</span>
        <span className="opacity-75 mr-auto">{getTextContent(message)}</span>
        <LoginCta />
      </div>
    </div>
  );
}
