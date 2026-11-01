import type { NativeProviderProtocol } from '@/shared';

export const OPENAI_ENDPOINT = 'https://api.openai.com/v1/chat/completions';
export const ANTHROPIC_ENDPOINT = 'https://api.anthropic.com/v1/messages';

/** A provider's documented URL and the protocol it speaks there. Model IDs stay the user's. */
export interface ProviderPreset {
  id: string;
  /** The provider's own name; not translated. */
  label: string;
  protocol: NativeProviderProtocol;
  endpoint: string;
}

export const PROVIDER_PRESETS: readonly ProviderPreset[] = [
  { id: 'openai', label: 'OpenAI', protocol: 'openai_chat_completions', endpoint: OPENAI_ENDPOINT },
  { id: 'anthropic', label: 'Anthropic', protocol: 'anthropic_messages', endpoint: ANTHROPIC_ENDPOINT },
  { id: 'openrouter', label: 'OpenRouter', protocol: 'openai_chat_completions', endpoint: 'https://openrouter.ai/api/v1/chat/completions' },
  { id: 'deepseek', label: 'DeepSeek', protocol: 'openai_chat_completions', endpoint: 'https://api.deepseek.com/chat/completions' },
];

/** The value of the Select when the profile's URL and protocol are not a known provider's. */
export const CUSTOM_PROVIDER = 'custom';

/** Which known provider a profile's pair names. Derived, so nothing new is stored. */
export function providerOf(protocol: string | undefined, endpoint: string | undefined): string {
  return PROVIDER_PRESETS.find(preset => preset.protocol === protocol && preset.endpoint === endpoint)?.id ?? CUSTOM_PROVIDER;
}
