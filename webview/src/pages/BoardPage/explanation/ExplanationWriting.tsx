import { useState, type ReactNode } from 'react';
import { CheckIcon } from '@heroicons/react/16/solid';
import { Button } from '@/components/Button';
import { useNow } from '@/hooks/useNow';
import { useTranslation } from '@/i18n';
import type { BitbucketExplanationPart, BitbucketExplanationStep, BitbucketExplanationView } from '@/shared';
import { GrowingTextarea } from '@/components/GrowingTextarea';
import { clock } from '../ReviewProgress';
import type { ExplainedKind } from './explanationHtml';

const PARTS: BitbucketExplanationPart[] = ['overview', 'concepts', 'flows', 'decisions', 'quiz'];

/** The steps of this run in order. The diff alone needs no checkout. */
export function writingSteps(view: BitbucketExplanationView, kind: ExplainedKind = 'pullRequest'): Array<{ step: BitbucketExplanationStep; state: 'done' | 'now' | 'next' }> {
  const wanted = view.wanted ?? PARTS;
  const steps: BitbucketExplanationStep[] = [
    kind,
    ...(view.source === 'model' ? [] : kind === 'change' ? ['checkout'] as const : ['fetch', 'checkout'] as const),
    ...PARTS.filter(part => wanted.includes(part)),
  ];
  const at = Math.max(0, steps.indexOf(view.step ?? kind));
  return steps.map((step, index) => ({ step, state: index < at ? 'done' : index === at ? 'now' : 'next' }));
}

/** How long something has run, by a clock that ticks; empty when nobody said since when. */
export function Elapsed({ since }: { since?: string }) {
  const start = Date.parse(since ?? '');
  const now = useNow(!Number.isNaN(start));
  if (Number.isNaN(start)) return null;
  return <span className="explain-clock">{clock(Math.max(0, now - start))}</span>;
}

/** Until the overview is there: what is being done, in order, with the step's own clock. */
export function WritingPanel({ view, kind }: { view: BitbucketExplanationView; kind: ExplainedKind }) {
  const { t } = useTranslation('explanation');
  const stats = view.diffStats;
  return (
    <div className="explain-start" data-explain-writing="">
      <h1>{t('writing.title')} <Elapsed since={view.since} /></h1>
      <p className="explain-intro">
        {stats ? t('writing.size', { count: stats.files, added: stats.added, removed: stats.removed }) : t(kind === 'change' ? 'change.writing.reading' : 'writing.reading')}
      </p>
      <ol className="explain-run">
        {writingSteps(view, kind).map(({ step, state }) => (
          <li key={step} data-state={state} aria-current={state === 'now' ? 'step' : undefined}>
            <span className="explain-run__mark" aria-hidden="true">{state === 'done' && <CheckIcon width={12} height={12} />}</span>
            <span>{t(`step.${step}`)}</span>
            {state === 'now' && <Elapsed since={view.stepSince} />}
          </li>
        ))}
      </ol>
      <p className="explain-hint">{t('writing.leave')}</p>
    </div>
  );
}

/** Before there is an explanation, or when it is wanted anew: what comes, and what to look at above all. */
export function StartPanel({ kind, options, error, focus: said = '', again, busy, onStart, onCancel }: {
  kind: ExplainedKind;
  /** What can be chosen beside the focus. */
  options?: ReactNode;
  /** Why the last run left nothing. */
  error?: string;
  focus?: string;
  /** There is an explanation that this one would replace. */
  again: boolean;
  busy: boolean;
  onStart: (focus: string) => void;
  onCancel?: () => void;
}) {
  const { t } = useTranslation('explanation');
  const [focus, setFocus] = useState(said);
  const own = (name: string) => t(kind === 'change' ? `change.${name}` : name);
  return (
    <form className="explain-start" onSubmit={event => { event.preventDefault(); onStart(focus.trim()); }}>
      <h1>{again ? t('start.againTitle') : own('start.title')}</h1>
      <p className="explain-intro">{again ? t('start.againText') : own('start.text')}</p>
      {!again && (
        <ul className="explain-start__parts">
          {PARTS.map(part => <li key={part}><b>{t(`chapter.${part}`)}</b><span>{t(`start.parts.${part}`)}</span></li>)}
        </ul>
      )}
      {error && <p role="alert" className="explain-error">{t('start.failed')} {error}</p>}
      {options}
      <label className="explain-start__focus">
        <span>{t('start.focus')}</span>
        <GrowingTextarea
          value={focus}
          onChange={event => setFocus(event.target.value)}
          minRows={2}
          maxHeight={220}
          maxLength={2000}
          placeholder={t('start.focusPlaceholder')}
          className="explain-box"
        />
      </label>
      <div className="explain-actions">
        <Button type="submit" size="lg" variant="primary" disabled={busy}>{t(error ? 'start.retry' : again ? 'start.again' : 'start.start')}</Button>
        {onCancel && <Button size="lg" variant="quiet" onClick={onCancel}>{t('start.cancel')}</Button>}
      </div>
      <p className="explain-hint">{own('start.note')}</p>
    </form>
  );
}
