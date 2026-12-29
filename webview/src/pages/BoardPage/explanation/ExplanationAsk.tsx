import { useState } from 'react';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import type { BitbucketExplanation } from '@/shared';
import { GrowingTextarea } from '@/components/GrowingTextarea';
import { messageOf } from '../useWork';
import { Line, Prose } from './ExplanationText';

/** The reader's own questions on a chapter, with the answers, and the box for the next one. */
export function AskSection({ questions, onAsk }: {
  questions: NonNullable<BitbucketExplanation['questions']>;
  onAsk: (question: string) => Promise<void>;
}) {
  const { t } = useTranslation('explanation');
  const [text, setText] = useState('');
  const [asking, setAsking] = useState<string | null>(null);
  const [error, setError] = useState('');
  const ask = async () => {
    const question = text.trim();
    if (!question || asking) return;
    setAsking(question);
    setError('');
    setText('');
    try {
      await onAsk(question);
    } catch (reason) {
      setError(messageOf(reason));
      // The question is not lost with the answer.
      setText(current => current || question);
    } finally {
      setAsking(null);
    }
  };
  return (
    <section className="explain-ask" aria-labelledby="explain-ask">
      <h2 id="explain-ask">{t('ask.title')}</h2>
      {(questions.length > 0 || asking) && (
        <ul>
          {questions.map(each => (
            <li key={each.id}>
              <h3><Line text={each.question} /></h3>
              <Prose text={each.answer} />
            </li>
          ))}
          {asking && (
            <li aria-busy="true">
              <h3>{asking}</h3>
              <p className="explain-writing" role="status">{t('ask.waiting')}</p>
            </li>
          )}
        </ul>
      )}
      <div className="explain-ask__row">
        <GrowingTextarea
          value={text}
          onChange={event => setText(event.target.value)}
          onKeyDown={event => {
            if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return;
            event.preventDefault();
            void ask();
          }}
          minRows={1}
          maxHeight={200}
          maxLength={2000}
          aria-label={t('ask.label')}
          placeholder={t('ask.placeholder')}
          className="explain-box"
        />
        <Button variant="primary" disabled={!text.trim() || asking !== null} onClick={() => void ask()}>{t('ask.send')}</Button>
      </div>
      {error && <p role="alert" className="explain-error">{error}</p>}
    </section>
  );
}
