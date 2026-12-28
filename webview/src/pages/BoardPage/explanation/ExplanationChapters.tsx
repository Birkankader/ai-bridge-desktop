import { ChevronRightIcon } from '@heroicons/react/16/solid';
import { ExclamationTriangleIcon, ShieldCheckIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import type {
  ExplanationConcept,
  ExplanationDecisions,
  ExplanationOverview,
  ExplanationReasonSource,
} from '@/shared';
import type { Chapter } from './chapters';
import { CodePlaces, type ShowInDiff } from './ExplanationCode';
import { Fold, Line, Prose } from './ExplanationText';

/** Where a reason comes from. One nobody wrote down is said to be the model's own reading of the code. */
function SourceTag({ source }: { source?: ExplanationReasonSource }) {
  const { t } = useTranslation('explanation');
  if (!source) return null;
  return <span className="explain-source" data-source={source}>{t(`source.${source}`)}</span>;
}

/** The whole change on one page: what it is, why, what it was and is now, and where to read on. */
export function OverviewChapter({ overview, leftOut = 0, flows, onOpen, onShow }: {
  overview: ExplanationOverview;
  /** How many places the model named that are not in the code. */
  leftOut?: number;
  /** The flow chapters: each is offered with what it is about. */
  flows: Chapter[];
  onOpen: (chapter: string) => void;
  onShow?: ShowInDiff;
}) {
  const { t } = useTranslation('explanation');
  const changes = overview.changes ?? [];
  const files = overview.files ?? [];
  const unsure = overview.unsure ?? [];
  const about = new Map((overview.flows ?? []).map(flow => [flow.name, flow.about]));
  const added = files.reduce((sum, file) => sum + file.added, 0);
  const removed = files.reduce((sum, file) => sum + file.removed, 0);
  return (
    <>
      <h1 className="explain-headline"><Line text={overview.headline} /></h1>
      <Prose text={overview.summary} className="explain-lead" />
      {overview.why && (
        <section className="explain-why" aria-labelledby="explain-why">
          <h2 id="explain-why">{t('overview.why')} <SourceTag source={overview.whySource} /></h2>
          <Prose text={overview.why} />
        </section>
      )}
      {changes.length > 0 && (
        <section aria-labelledby="explain-changes">
          <h2 id="explain-changes">{t('overview.changes')}</h2>
          <ul className="explain-changes">
            {changes.map(change => (
              <li key={change.topic}>
                <h3><Line text={change.topic} /></h3>
                <div className="explain-pair" data-alone={change.before ? undefined : ''}>
                  {change.before && <div data-when="before"><b>{t('overview.before')}</b><Prose text={change.before} /></div>}
                  <div data-when="now"><b>{t(change.before ? 'overview.now' : 'overview.new')}</b><Prose text={change.after} /></div>
                </div>
                {change.code && change.code.length > 0 && (
                  <Fold summary={t('code.show')} data="change"><CodePlaces places={change.code} onShow={onShow} /></Fold>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}
      {flows.length > 0 && (
        <section aria-labelledby="explain-flows">
          <h2 id="explain-flows">{t('overview.flows')}</h2>
          <ul className="explain-doors">
            {flows.map(flow => (
              <li key={flow.id}>
                <button type="button" onClick={() => onOpen(flow.id)} data-explain-door={flow.name}>
                  <span className="min-w-0">
                    <strong><Line text={flow.name ?? ''} /></strong>
                    {about.get(flow.name ?? '') && <span><Line text={about.get(flow.name ?? '')!} /></span>}
                  </span>
                  <ChevronRightIcon width={16} height={16} aria-hidden="true" className="rtl:-scale-x-100" />
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
      {files.length > 0 && (
        <Fold
          data="files"
          className="explain-fold--section"
          summary={<>{t('overview.files', { count: files.length })} <span className="explain-count"><ins>+{added}</ins> <del>−{removed}</del></span></>}
        >
          <ul className="explain-files">
            {files.map(file => (
              <li key={file.path}>
                <p>
                  <span className="explain-files__path" dir="ltr">{file.path}</span>
                  {file.kind !== 'changed' && <span className="explain-source">{t(`file.${file.kind}`)}</span>}
                  <span className="explain-count"><ins>+{file.added}</ins> <del>−{file.removed}</del></span>
                </p>
                {file.was && <p className="explain-files__was" dir="ltr">{file.was}</p>}
                {file.role && <p><Line text={file.role} /></p>}
              </li>
            ))}
          </ul>
        </Fold>
      )}
      {(unsure.length > 0 || leftOut > 0) && (
        <section className="explain-unsure" aria-labelledby="explain-unsure">
          <h2 id="explain-unsure"><ExclamationTriangleIcon width={16} height={16} aria-hidden="true" />{t('overview.unsure')}</h2>
          <ul>
            {unsure.map(each => <li key={each}><Line text={each} /></li>)}
            {leftOut > 0 && <li>{t('leftOut', { count: leftOut })}</li>}
          </ul>
        </section>
      )}
    </>
  );
}

/** The words needed before the code is read: what each means, then what it is in this change. */
export function ConceptsChapter({ concepts, onShow }: { concepts: ExplanationConcept[]; onShow?: ShowInDiff }) {
  const { t } = useTranslation('explanation');
  return (
    <>
      <h1>{t('chapter.concepts')}</h1>
      <p className="explain-intro">{t('concepts.intro')}</p>
      <ul className="explain-terms">
        {concepts.map(concept => (
          <li key={concept.term}>
            <h2><Line text={concept.term} /><span>{t(`concepts.kind.${concept.kind}`)}</span></h2>
            <div>
              <Prose text={concept.simple} />
              {concept.here && <div className="explain-here"><b>{t('concepts.here')}</b><Prose text={concept.here} /></div>}
              {concept.detail && <Fold summary={t('concepts.detail')} data="detail"><Prose text={concept.detail} /></Fold>}
              {concept.code && concept.code.length > 0 && (
                <Fold summary={t('code.show')} data="concept"><CodePlaces places={concept.code} onShow={onShow} /></Fold>
              )}
            </div>
          </li>
        ))}
      </ul>
    </>
  );
}

/** Why it is built this way, what can go wrong, and what somebody senior would ask about it. */
export function DecisionsChapter({ part, onShow }: { part: ExplanationDecisions; onShow?: ShowInDiff }) {
  const { t } = useTranslation('explanation');
  const decisions = part.decisions ?? [];
  const risks = part.risks ?? [];
  const questions = part.questions ?? [];
  return (
    <>
      <h1>{t('chapter.decisions')}</h1>
      {decisions.length > 0 && (
        <section aria-labelledby="explain-decisions">
          <h2 id="explain-decisions">{t('decisions.title')}</h2>
          <ul className="explain-decisions">
            {decisions.map(decision => (
              <li key={decision.title}>
                <h3><Line text={decision.title} /></h3>
                <dl>
                  {decision.choice && <><dt>{t('decisions.choice')}</dt><dd><Prose text={decision.choice} /></dd></>}
                  <dt>{t('decisions.reason')}</dt>
                  <dd><Prose text={decision.reason} /><SourceTag source={decision.reasonSource} /></dd>
                  {decision.alternative && <><dt>{t('decisions.alternative')}</dt><dd><Prose text={decision.alternative} /></dd></>}
                  {decision.cost && <><dt>{t('decisions.cost')}</dt><dd><Prose text={decision.cost} /></dd></>}
                </dl>
                {decision.code && decision.code.length > 0 && (
                  <Fold summary={t('code.show')} data="decision"><CodePlaces places={decision.code} onShow={onShow} /></Fold>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}
      {risks.length > 0 && (
        <section aria-labelledby="explain-risks">
          <h2 id="explain-risks">{t('decisions.risks')}</h2>
          <ul className="explain-risks">
            {risks.map(risk => (
              <li key={risk.title} data-handled={risk.handled ? '' : undefined}>
                {risk.handled
                  ? <ShieldCheckIcon width={18} height={18} aria-hidden="true" />
                  : <ExclamationTriangleIcon width={18} height={18} aria-hidden="true" />}
                <div className="min-w-0">
                  <h3><Line text={risk.title} /></h3>
                  <Prose text={risk.text} />
                  <div className="explain-risks__handled">
                    {risk.handled ? <><b>{t('decisions.handled')}</b><Prose text={risk.handled} /></> : <b>{t('decisions.unhandled')}</b>}
                  </div>
                  {risk.code && risk.code.length > 0 && (
                    <Fold summary={t('code.show')} data="risk"><CodePlaces places={risk.code} onShow={onShow} /></Fold>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </section>
      )}
      {questions.length > 0 && (
        <section aria-labelledby="explain-senior">
          <h2 id="explain-senior">{t('decisions.questions')}</h2>
          <p className="explain-intro">{t('decisions.questionsHint')}</p>
          <div className="explain-senior">
            {questions.map(each => (
              <Fold key={each.question} summary={<Line text={each.question} />} data="senior">
                <Prose text={each.answer} />
                <CodePlaces places={each.code} onShow={onShow} />
              </Fold>
            ))}
          </div>
        </section>
      )}
    </>
  );
}
