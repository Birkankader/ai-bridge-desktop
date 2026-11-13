import type { CSSProperties } from 'react';

/**
 * What the board draws while it waits: the shapes of what will arrive, with one band of light
 * crossing them (`board-skel` in board.css). They say nothing to a screen reader; the page says
 * "Loading..." beside them in a `role="status"` line.
 */
function Bone({ className = '', style }: { className?: string; style?: CSSProperties }) {
  return <span className={`board-skel ${className}`} style={style} />;
}

/** The line a screen reader hears while shapes stand in for what is loading. */
export function LoadingStatus({ text }: { text: string }) {
  return <p role="status" className="sr-only">{text}</p>;
}

/** How wide the two summary lines of the card at [index] are, so no two neighbours look alike. */
const SUMMARY: Array<[string, string | null]> = [['92%', '58%'], ['74%', null], ['86%', '34%'], ['66%', null]];
/** How many cards wait in the lane at [index]. */
const CARDS = [3, 2, 1, 2];

/** One issue card to come: its tile and key, its summary, its priority and the person. */
export function CardSkeleton({ index = 0 }: { index?: number }) {
  const [first, second] = SUMMARY[index % SUMMARY.length];
  return (
    <div className="board-skel-card px-2.5 pb-2.5 pt-2" aria-hidden="true" data-card-skeleton="">
      <div className="flex items-center gap-2">
        <Bone className="h-5 w-5" />
        <Bone className="h-[10px] w-14" />
        <span className="flex-1" />
        <Bone className="h-5 w-5 !rounded-full" />
      </div>
      <Bone className="mt-2.5 h-[11px]" style={{ width: first }} />
      {second && <Bone className="mt-1.5 h-[11px]" style={{ width: second }} />}
      <Bone className="mt-3 h-[9px] w-20" />
    </div>
  );
}

/** The cards of one lane while the issues load. */
export function LaneSkeleton({ lane }: { lane: number }) {
  return (
    <>
      {Array.from({ length: CARDS[lane % CARDS.length] }, (_, index) => <CardSkeleton key={index} index={lane + index} />)}
    </>
  );
}

/** The lanes of the well while the page does not know its columns yet: no name is said that may be wrong. */
export function LanesSkeleton({ lanes = 3 }: { lanes?: number }) {
  return (
    <>
      {Array.from({ length: lanes }, (_, lane) => (
        <div key={lane} className="board-column flex min-w-[264px] flex-1 basis-0 flex-col" aria-hidden="true" data-lane-skeleton="">
          <div className="board-column__head flex h-[38px] items-center gap-2 px-3.5">
            <Bone className="h-[10px] w-[10px] !rounded-full" />
            <Bone className="h-[10px] w-20" />
          </div>
          <div className="space-y-2 p-2"><LaneSkeleton lane={lane} /></div>
        </div>
      ))}
    </>
  );
}

/** The whole Issues tab before the page knows whether Jira is connected: the bar and the well. */
export function BoardSkeleton({ label }: { label: string }) {
  return (
    <>
      <LoadingStatus text={label} />
      <div className="flex flex-wrap items-center gap-2 px-4 pb-2.5 pt-3" aria-hidden="true">
        <Bone className="h-[34px] min-w-[240px] flex-1 !rounded-[10px]" />
        <Bone className="h-[34px] w-[190px] !rounded-[10px]" />
      </div>
      <div className="board-well mx-4 mb-4 flex min-h-0 flex-1 overflow-hidden" aria-hidden="true">
        <LanesSkeleton />
      </div>
    </>
  );
}

/** How wide the title of the pull request row at [index] is. */
const TITLES = ['72%', '54%', '64%'];
/** How many reviewers the row at [index] waits for. */
const REVIEWERS = [2, 3, 1];

/** One pull request row to come: the score's ring, the line above the title, the title, the branches, the reviewers. */
export function PullRequestRowSkeleton({ index = 0 }: { index?: number }) {
  return (
    <li className="board-skel-row flex items-center gap-3 py-3 pe-3 ps-4" aria-hidden="true" data-pull-request-skeleton="">
      <Bone className="h-10 w-10 shrink-0 !rounded-full" />
      <span className="min-w-0 flex-1">
        <Bone className="h-[9px] w-36 max-w-full" />
        <Bone className="mt-2.5 h-[12px]" style={{ width: TITLES[index % TITLES.length] }} />
        <span className="mt-2.5 flex items-center gap-2">
          <Bone className="h-[14px] w-24" />
          <Bone className="h-[14px] w-12" />
          <Bone className="h-[9px] w-16" />
        </span>
      </span>
      <span className="board-avatars flex shrink-0 items-center">
        {Array.from({ length: REVIEWERS[index % REVIEWERS.length] }, (_, at) => <Bone key={at} className="h-[22px] w-[22px] !rounded-full" />)}
      </span>
    </li>
  );
}

/** A list of pull requests while Bitbucket is asked for it. */
export function PullRequestListSkeleton({ rows = 3 }: { rows?: number }) {
  return (
    <ul className="space-y-2.5" data-pull-requests-skeleton="">
      {Array.from({ length: rows }, (_, index) => <PullRequestRowSkeleton key={index} index={index} />)}
    </ul>
  );
}

/** A number of the review lane that is not known yet. */
export function CountSkeleton() {
  return <Bone className="h-[18px] w-5" />;
}

/** An issue's detail while it loads: the grid of fields, then the lines of a description. */
export function DetailSkeleton() {
  return (
    <div aria-hidden="true" data-detail-skeleton="">
      <div className="grid grid-cols-2 gap-x-4 gap-y-4 sm:grid-cols-3">
        {[52, 64, 88, 96, 80, 60].map((width, index) => (
          <div key={index}>
            <Bone className="h-[8px] w-12" />
            <Bone className="mt-2 h-[11px]" style={{ width }} />
          </div>
        ))}
      </div>
      <Bone className="mt-7 h-[9px] w-20" />
      <Bone className="mt-3 h-[11px] w-[94%]" />
      <Bone className="mt-2 h-[11px] w-[88%]" />
      <Bone className="mt-2 h-[11px] w-[52%]" />
    </div>
  );
}

/** A form while what fills it loads: a label and a field, [fields] times, the last one tall. */
export function FormSkeleton({ fields = 3 }: { fields?: number }) {
  return (
    <div className="space-y-4" aria-hidden="true" data-form-skeleton="">
      {Array.from({ length: fields }, (_, index) => (
        <div key={index}>
          <Bone className="h-[9px] w-20" />
          <Bone className={`mt-2 w-full !rounded-lg ${index === fields - 1 ? 'h-24' : 'h-8'}`} />
        </div>
      ))}
    </div>
  );
}

/** Pills to come: the moves an issue can make, while Jira is asked for them. */
export function PillsSkeleton() {
  return (
    <div className="flex gap-1.5" aria-hidden="true">
      <Bone className="h-7 w-28 !rounded-full" />
      <Bone className="h-7 w-20 !rounded-full" />
    </div>
  );
}
