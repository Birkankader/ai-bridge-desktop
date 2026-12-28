import { useEffect, useRef, useState } from 'react';
import { ChevronLeftIcon, ChevronRightIcon } from '@heroicons/react/16/solid';
import {
  ArrowDownTrayIcon,
  ArrowsRightLeftIcon,
  CloudIcon,
  Cog6ToothIcon,
  FlagIcon,
  PencilSquareIcon,
  PlayIcon,
} from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { Tabs } from '@/components/Tabs';
import { useTranslation } from '@/i18n';
import type { ExplanationFlow, ExplanationStepKind } from '@/shared';
import { CodePlaces, type ShowInDiff } from './ExplanationCode';
import { Line, Prose } from './ExplanationText';

const KIND_ICON: Record<ExplanationStepKind, typeof PlayIcon> = {
  start: PlayIcon,
  read: ArrowDownTrayIcon,
  process: Cog6ToothIcon,
  decision: ArrowsRightLeftIcon,
  external: CloudIcon,
  write: PencilSquareIcon,
  end: FlagIcon,
};

type Side = 'now' | 'before' | 'both';

/**
 * One path through the code, step by step: the steps as a line on the left, and beside it the step
 * that is open, with its code as it is now and as it was. The arrow keys walk along the line.
 */
export function FlowChapter({ flow, seen, onStep, onShow }: {
  flow: ExplanationFlow;
  /** The steps opened before, by index. */
  seen: readonly number[];
  onStep: (index: number) => void;
  onShow?: ShowInDiff;
}) {
  const { t } = useTranslation('explanation');
  const [open, setOpen] = useState(0);
  const [side, setSide] = useState<Side>('now');
  const rail = useRef<HTMLOListElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const shown = useRef(open);
  const report = useRef(onStep);
  report.current = onStep;
  const last = flow.steps.length - 1;
  const step = flow.steps[Math.min(open, last)];
  useEffect(() => {
    report.current(open);
    // A step is read from its top: under a long one, or in a narrow window under the list, its title may be out of sight.
    if (shown.current !== open) title.current?.scrollIntoView?.({ block: 'nearest' });
    shown.current = open;
  }, [open]);

  const go = (index: number, focusRail = false) => {
    const next = Math.max(0, Math.min(last, index));
    setOpen(next);
    if (focusRail) rail.current?.querySelectorAll<HTMLButtonElement>('button')[next]?.focus();
  };

  const facts = [
    ['starts', flow.starts],
    ['input', flow.input],
    ['output', flow.output],
  ].filter((fact): fact is [string, string] => Boolean(fact[1]));

  return (
    <>
      <h1><Line text={flow.name} /></h1>
      {flow.goal && <Prose text={flow.goal} className="explain-lead" />}
      {facts.length > 0 && (
        <dl className="explain-facts">
          {facts.map(([name, text]) => <div key={name}><dt>{t(`flow.${name}`)}</dt><dd><Line text={text} /></dd></div>)}
        </dl>
      )}
      <div className="explain-flow">
        <ol
          ref={rail}
          className="explain-steps"
          aria-label={t('flow.steps')}
          onKeyDown={event => {
            const to = event.key === 'ArrowDown' ? open + 1 : event.key === 'ArrowUp' ? open - 1 : event.key === 'Home' ? 0 : event.key === 'End' ? last : null;
            if (to === null) return;
            event.preventDefault();
            go(to, true);
          }}
        >
          {flow.steps.map((each, index) => {
            const Icon = KIND_ICON[each.kind] ?? Cog6ToothIcon;
            return (
              <li key={index} data-seen={seen.includes(index) || index === open ? '' : undefined}>
                <button
                  type="button"
                  tabIndex={index === open ? 0 : -1}
                  aria-current={index === open ? 'step' : undefined}
                  onClick={() => go(index)}
                  data-kind={each.kind}
                  data-explain-step={index + 1}
                >
                  <span className="explain-steps__mark"><Icon width={14} height={14} aria-hidden="true" /></span>
                  <span className="min-w-0">
                    <span className="explain-steps__kind">{index + 1} · {t(`flow.kind.${each.kind}`)}</span>
                    <span className="explain-steps__title"><Line text={each.title} /></span>
                  </span>
                  {each.before && <span className="explain-steps__was" title={t('flow.hasBefore')} aria-label={t('flow.hasBefore')} role="img" />}
                </button>
              </li>
            );
          })}
        </ol>
        <div className="explain-step">
          <h2 ref={title}><span className="explain-step__n">{open + 1}/{flow.steps.length}</span> <Line text={step.title} /></h2>
          {step.before && (
            <Tabs<Side>
              look="segmented"
              size="sm"
              label={t('flow.side')}
              value={side}
              onSelect={setSide}
              items={[
                { id: 'now', label: t('flow.now') },
                { id: 'before', label: t('flow.before') },
                { id: 'both', label: t('flow.both') },
              ]}
            />
          )}
          <div className="explain-step__sides" data-both={step.before && side === 'both' ? '' : undefined}>
            {step.before && side !== 'now' && (
              <div data-when="before">
                {side === 'both' && <b>{t('flow.before')}</b>}
                <Prose text={step.before.text} />
                <CodePlaces places={step.before.code} onShow={onShow} />
              </div>
            )}
            {(!step.before || side !== 'before') && (
              <div data-when="now">
                {step.before && side === 'both' && <b>{t('flow.now')}</b>}
                <Prose text={step.text} />
                <CodePlaces places={step.code} onShow={onShow} />
              </div>
            )}
          </div>
          <div className="explain-step__walk">
            <Button size="sm" variant="quiet" disabled={open === 0} onClick={() => go(open - 1)}>
              <ChevronLeftIcon width={14} height={14} aria-hidden="true" className="rtl:-scale-x-100" />{t('flow.previous')}
            </Button>
            <Button size="sm" disabled={open === last} onClick={() => go(open + 1)} data-explain-next-step="">
              {t('flow.next')}<ChevronRightIcon width={14} height={14} aria-hidden="true" className="rtl:-scale-x-100" />
            </Button>
          </div>
        </div>
      </div>
    </>
  );
}
