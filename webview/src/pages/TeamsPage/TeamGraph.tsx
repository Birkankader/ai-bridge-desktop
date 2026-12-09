import { stepLabel } from '@/components/TaskPlanSteps';
import { useTranslation } from '@/i18n';
import type { NativeTaskPlanStep } from '@/shared';

const COLUMN = 104;
const ROW = 46;
const LEFT = 44;
const TOP = 14;
const RADIUS = 11;
const LABEL = 13;

/** How many steps come before each step at most: its column in the drawing. A loop counts as none. */
function depths(steps: NativeTaskPlanStep[]): Map<string, number> {
  const byId = new Map(steps.map(step => [step.id, step]));
  const found = new Map<string, number>();
  const visit = (step: NativeTaskPlanStep, path: Set<string>): number => {
    const known = found.get(step.id);
    if (known !== undefined) return known;
    if (path.has(step.id)) return 0;
    path.add(step.id);
    const before = (step.depends_on ?? []).flatMap(id => {
      const other = byId.get(id);
      return other ? [visit(other, path)] : [];
    });
    path.delete(step.id);
    const depth = before.length ? 1 + Math.max(...before) : 0;
    found.set(step.id, depth);
    return depth;
  };
  steps.forEach(step => visit(step, new Set()));
  return found;
}

/**
 * A team's steps drawn in the Ledger view: one numbered circle a step in the column of how many
 * steps come before it, the agent's name under it, a line from each step to the ones that wait for
 * it. The list of steps is its name for a screen reader.
 */
export function TeamGraph({ name, steps }: { name: string; steps: NativeTaskPlanStep[] }) {
  const { t } = useTranslation('teams');
  if (steps.length === 0) return null;
  const columns = depths(steps);
  const rows = new Map<number, number>();
  const place = new Map<string, { x: number; y: number; n: number }>();
  steps.forEach((step, index) => {
    const column = columns.get(step.id) ?? 0;
    const row = rows.get(column) ?? 0;
    rows.set(column, row + 1);
    place.set(step.id, { x: LEFT + column * COLUMN, y: TOP + row * ROW, n: index + 1 });
  });
  const spots = [...place.values()];
  const width = Math.max(300, Math.max(...spots.map(spot => spot.x)) + LEFT);
  const height = Math.max(...spots.map(spot => spot.y)) + 32;
  const general = t('card.general');
  const label = t('card.graph', { name, steps: steps.map((step, index) => `${index + 1}. ${stepLabel(step, general)}`).join('; ') });
  return (
    <svg className="team-graph" viewBox={`0 0 ${width} ${height}`} role="img" aria-label={label} data-team-graph="">
      {steps.flatMap(step => (step.depends_on ?? []).flatMap(id => {
        const from = place.get(id);
        const to = place.get(step.id);
        if (!from || !to) return [];
        const middle = to.x - 22;
        return [<path key={`${id}>${step.id}`} className="team-graph__edge" d={`M${from.x + RADIUS} ${from.y}H${middle}V${to.y}H${to.x - RADIUS}`} />];
      }))}
      {steps.map(step => {
        const spot = place.get(step.id)!;
        const who = step.agent || general;
        return (
          <g key={step.id} className="team-graph__node" data-general={step.agent ? undefined : ''}>
            <title>{step.title.trim() ? `${spot.n}. ${step.title} · ${who}` : `${spot.n}. ${who}`}</title>
            <circle cx={spot.x} cy={spot.y} r={RADIUS} />
            <text x={spot.x} y={spot.y + 0.5}>{spot.n}</text>
            <text className="team-graph__label" x={spot.x} y={spot.y + 22}>{who.length > LABEL ? `${who.slice(0, LABEL - 1)}…` : who}</text>
          </g>
        );
      })}
    </svg>
  );
}
