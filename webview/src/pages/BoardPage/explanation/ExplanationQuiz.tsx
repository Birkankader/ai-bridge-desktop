import { useMemo, useState } from 'react';
import { CheckIcon, XMarkIcon } from '@heroicons/react/16/solid';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import type { ExplanationChoice, ExplanationOpenQuestion, ExplanationQuiz } from '@/shared';
import { GrowingTextarea } from '@/components/GrowingTextarea';
import { messageOf } from '../useWork';
import { shuffledOptions, type QuizAnswer } from './chapters';
import { CodePlaces, type ShowInDiff } from './ExplanationCode';
import { Fold, Line, Prose } from './ExplanationText';
import type { Verdict } from './useExplanations';

type Judge = (exercise: { question: string; expected: string; answer: string }) => Promise<{ verdict: Verdict; feedback: string }>;

/** One question with options. The answer is said at once, with why, and stays until it is tried again. */
function Choice({ question, answer, onAnswer, onShow }: {
  question: ExplanationChoice; answer?: QuizAnswer; onAnswer: (answer: QuizAnswer | null) => void; onShow?: ShowInDiff;
}) {
  const { t } = useTranslation('explanation');
  const options = useMemo(() => shuffledOptions(question), [question]);
  const picked = answer && 'picked' in answer ? answer.picked : null;
  const chosen = picked === null ? null : question.options[picked] ?? null;
  return (
    <>
      <CodePlaces places={question.code} onShow={onShow} />
      <ul className="explain-options">
        {options.map(option => {
          const told = chosen !== null && (option.index === picked || option.right);
          return (
            <li key={option.index}>
              <button
                type="button"
                disabled={chosen !== null}
                aria-pressed={option.index === picked}
                data-told={told ? (option.right ? 'right' : 'wrong') : undefined}
                onClick={() => onAnswer({ picked: option.index })}
              >
                <span className="explain-options__mark" aria-hidden="true">
                  {told && (option.right ? <CheckIcon width={14} height={14} /> : <XMarkIcon width={14} height={14} />)}
                </span>
                <span className="min-w-0">
                  <Line text={option.text} />
                  {told && <span className="sr-only"> ({t(option.right ? 'quiz.right' : 'quiz.wrong')})</span>}
                </span>
              </button>
              {told && option.why && <div className="explain-options__why"><Prose text={option.why} /></div>}
            </li>
          );
        })}
      </ul>
      {chosen && (
        <p className="explain-verdict" role="status" data-verdict={chosen.right ? 'right' : 'wrong'}>
          <span>{t(chosen.right ? 'quiz.right' : 'quiz.wrong')}</span>
          {!chosen.right && <Button size="sm" variant="quiet" onClick={() => onAnswer(null)}>{t('quiz.again')}</Button>}
        </p>
      )}
    </>
  );
}

/** A question answered in the reader's own words, which the model compares with what was expected. */
function Open({ question, answer, onAnswer, judge, onShow }: {
  question: ExplanationOpenQuestion; answer?: QuizAnswer; onAnswer: (answer: QuizAnswer | null) => void; judge: Judge; onShow?: ShowInDiff;
}) {
  const { t } = useTranslation('explanation');
  const kept = answer && 'text' in answer ? answer : null;
  const [text, setText] = useState(kept?.text ?? '');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const done = Boolean(kept?.verdict || kept?.shown);
  const check = async () => {
    setBusy(true);
    setError('');
    try {
      const said = await judge({ question: question.question, expected: question.expected, answer: text.trim() });
      onAnswer({ text: text.trim(), verdict: said.verdict, feedback: said.feedback });
    } catch (reason) {
      setError(messageOf(reason));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <CodePlaces places={question.code} onShow={onShow} />
      <GrowingTextarea
        value={text}
        onChange={event => setText(event.target.value)}
        minRows={3}
        readOnly={busy || done}
        aria-label={t('quiz.yourAnswer')}
        placeholder={t('quiz.yourAnswer')}
        className="explain-box"
      />
      {!done && (
        <div className="explain-actions">
          <Button size="sm" variant="primary" disabled={busy || !text.trim()} onClick={() => void check()}>{t(busy ? 'quiz.checking' : 'quiz.check')}</Button>
          <Button size="sm" variant="quiet" disabled={busy} onClick={() => onAnswer({ text: text.trim(), shown: true })}>{t('quiz.show')}</Button>
        </div>
      )}
      {error && <p role="alert" className="explain-error">{error}</p>}
      {done && (
        <div className="explain-verdict explain-verdict--open" role="status" data-verdict={kept?.verdict}>
          {kept?.verdict && <span>{t(`quiz.verdict.${kept.verdict}`)}</span>}
          {kept?.feedback && <Prose text={kept.feedback} />}
          <div><b>{t('quiz.expected')}</b><Prose text={question.expected} /></div>
          <Button size="sm" variant="quiet" onClick={() => { onAnswer(null); setText(''); }}>{t('quiz.again')}</Button>
        </div>
      )}
    </>
  );
}

/** Questions on what was read, answered on the spot, and a few things to do in the code itself. */
export function QuizChapter({ quiz, answers, onAnswer, judge, onShow }: {
  quiz: ExplanationQuiz;
  answers: Record<string, QuizAnswer>;
  onAnswer: (question: string, answer: QuizAnswer | null) => void;
  judge: Judge;
  onShow?: ShowInDiff;
}) {
  const { t } = useTranslation('explanation');
  const questions = quiz.questions ?? [];
  const tasks = quiz.tasks ?? [];
  const isRight = (question: ExplanationChoice | ExplanationOpenQuestion) => {
    const answer = answers[question.question];
    if (!answer) return false;
    if ('picked' in answer) return question.type === 'choice' && question.options[answer.picked]?.right === true;
    return answer.verdict === 'right';
  };
  const answered = questions.filter(question => answers[question.question]).length;
  return (
    <>
      <h1>{t('chapter.quiz')}</h1>
      {questions.length > 0 && (
        <>
          <p className="explain-intro">
            {answered === 0
              ? t('quiz.intro', { count: questions.length })
              : t('quiz.score', { right: questions.filter(isRight).length, answered, total: questions.length })}
          </p>
          <ol className="explain-quiz">
            {questions.map((question, index) => (
              <li key={question.question} data-explain-question={question.type}>
                <h2><span className="explain-step__n">{index + 1}</span> <Line text={question.question} /></h2>
                {question.type === 'choice'
                  ? <Choice question={question} answer={answers[question.question]} onAnswer={answer => onAnswer(question.question, answer)} onShow={onShow} />
                  : <Open question={question} answer={answers[question.question]} onAnswer={answer => onAnswer(question.question, answer)} judge={judge} onShow={onShow} />}
              </li>
            ))}
          </ol>
        </>
      )}
      {tasks.length > 0 && (
        <section aria-labelledby="explain-tasks">
          <h2 id="explain-tasks">{t('quiz.tasks')}</h2>
          <p className="explain-intro">{t('quiz.tasksHint')}</p>
          <ul className="explain-tasks">
            {tasks.map(task => (
              <li key={task.title}>
                <h3><Line text={task.title} /></h3>
                <Prose text={task.text} />
                <CodePlaces places={task.code} onShow={onShow} />
                {task.answer && <Fold summary={t('quiz.taskAnswer')} data="task"><Prose text={task.answer} /></Fold>}
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}
