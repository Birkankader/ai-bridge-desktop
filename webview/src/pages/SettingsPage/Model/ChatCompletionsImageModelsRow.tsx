import { SettingKey } from '@/types/settings';
import { ModelListRow } from './ModelListRow';

/**
 * Models whose gateway reads images only on its OpenAI-compatible
 * /v1/chat/completions. The backend sends their image requests there, through
 * a local proxy that translates both ways; everything else stays on /v1/messages.
 */
export function ChatCompletionsImageModelsRow() {
  return (
    <ModelListRow
      settingKey={SettingKey.CHAT_COMPLETIONS_IMAGE_MODELS}
      label="general.chatCompletionsImageModels.label"
      description="general.chatCompletionsImageModels.description"
      placeholder="general.chatCompletionsImageModels.placeholder"
    />
  );
}
