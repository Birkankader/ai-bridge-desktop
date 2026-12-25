import { useEffect, useId, useState } from 'react';
import { useTranslation } from '@/i18n';
import { MessageType, type NativeModelList, type NativeProviderFile } from '@/shared';
import { chatModels } from '@/utils/chatModels';
import { field, fieldError, fieldHint, fieldLabel } from '../styles';
import { MAX_MODEL } from './agentRules';

interface Props {
  /** The model ID as typed; empty is the chat's own model. */
  value: string;
  onChange: (next: string) => void;
  send: <T>(type: MessageType, payload?: Record<string, unknown>) => Promise<T>;
  disabled?: boolean;
  /** The core's refusal about this field. */
  error?: string;
}

/**
 * The model an agent's tasks run on: a model ID of the chat's provider, or nothing for the chat's own
 * model. The provider's own list is offered while typing and the field stays free text, because a
 * gateway may serve a model it does not list. A name the list does not hold is said to be one before
 * the save: such a task runs on the chat's model.
 */
export function ModelField({ value, onChange, send, disabled = false, error }: Props) {
  const { t } = useTranslation('teams');
  const ids = useId();
  // Only a list the gateway itself gave can say a model is missing; the fallback list says nothing.
  const [listed, setListed] = useState<string[] | null>(null);
  // Its active profile names the models of the list that answer no chat.
  const [provider, setProvider] = useState<NativeProviderFile | null>(null);

  useEffect(() => {
    let current = true;
    send<NativeModelList>(MessageType.GET_NATIVE_MODELS, {})
      .then((list) => { if (current && list.source === 'gateway') setListed(list.models); })
      .catch(() => { /* No list: the field is plain text. */ });
    send<NativeProviderFile>(MessageType.GET_NATIVE_PROVIDER)
      .then((file) => { if (current) setProvider(file); })
      .catch(() => { /* The whole list is offered then. */ });
    return () => { current = false; };
  }, [send]);

  const typed = value.trim();
  const offered = listed && chatModels(listed, provider, typed);
  const unlisted = listed !== null && typed !== '' && typed.toLowerCase() !== 'inherit' && !listed.includes(typed);
  const describedBy = [`${ids}-hint`, unlisted && `${ids}-unlisted`, error && `${ids}-error`].filter(Boolean).join(' ');

  return (
    <div data-agent-model>
      <label className={fieldLabel} htmlFor={`${ids}-input`}>{t('agents.editor.model')}</label>
      <input
        id={`${ids}-input`}
        dir="ltr"
        list={offered ? `${ids}-models` : undefined}
        value={value}
        readOnly={disabled}
        maxLength={MAX_MODEL}
        spellCheck={false}
        autoComplete="off"
        placeholder={t('agents.editor.modelPlaceholder')}
        aria-invalid={Boolean(error)}
        aria-describedby={describedBy}
        // One line: a model ID has no line break.
        onChange={(event) => onChange(event.target.value.replace(/[\r\n]/g, ''))}
        className={`${field} mt-1 font-mono`}
      />
      {offered && (
        <datalist id={`${ids}-models`}>
          {offered.map(model => <option key={model} value={model} />)}
        </datalist>
      )}
      <p id={`${ids}-hint`} className={fieldHint}>{t('agents.editor.modelHint')}</p>
      {unlisted && (
        <p id={`${ids}-unlisted`} role="status" data-agent-model-unlisted className={`${fieldHint} text-state-warning-fg`}>
          {t('agents.editor.modelUnlisted')}
        </p>
      )}
      {error && <p id={`${ids}-error`} role="status" data-field-error="model" className={fieldError}>{error}</p>}
    </div>
  );
}
