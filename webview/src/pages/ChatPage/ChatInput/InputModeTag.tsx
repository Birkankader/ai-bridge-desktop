import { ChevronDownIcon } from '@heroicons/react/20/solid';
import { InputMode, INPUT_MODES } from '../../../types/chatInput';
import { ModeIcon } from './ModeIcon';
import {Tag} from "@/pages/ChatPage/ChatInput/Tag.tsx";
import { useTranslation } from '@/i18n';
import { agentName, useChatHarness } from '@/hooks/useChatHarness';

interface InputModeTagProps {
  mode: InputMode;
  /** Its list of modes is open. */
  open: boolean;
  onClick: () => void;
}

export function InputModeTag({ mode, open, onClick }: InputModeTagProps) {
  const config = INPUT_MODES[mode];
  const { t } = useTranslation('aibridge');
  const agent = agentName(useChatHarness());
  const label = t(`modes.${mode}.label`, { defaultValue: config.label });
  return (
      <Tag
        title={t(`modes.${mode}.description`, { defaultValue: config.description, agent })}
        onClick={onClick}
        aria-expanded={open}
        data-mode={mode}
      >
        <ModeIcon mode={mode} className="w-[20px] h-[20px]" />
        <span>{label}</span>
        {/* The one toolbar control that opens a list says so. */}
        <ChevronDownIcon className="w-[14px] h-[14px] shrink-0 opacity-60" aria-hidden="true" />
      </Tag>
  );
}
