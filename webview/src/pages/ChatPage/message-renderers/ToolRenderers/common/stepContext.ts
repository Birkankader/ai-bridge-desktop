import { createContext, useContext } from 'react';

/**
 * Whether the tool step being drawn sits in a grouped card (consecutive steps
 * share one bordered card, divided by hairlines) rather than standing alone.
 * The group provides `true`; every step provides `false` again around its own
 * detail, so a step nested inside another step's detail (a sub-agent's calls)
 * is not mistaken for a member of the outer group.
 */
export const StepGroupContext = createContext(false);

export function useInStepGroup(): boolean {
  return useContext(StepGroupContext);
}

/**
 * True while a tool's full detail is drawn inside an expanded step. The step
 * line already carries the status mark, so `ToolWrapper` leaves out its own
 * bullet and its outer padding there.
 */
export const InsideStepContext = createContext(false);

export function useInsideStep(): boolean {
  return useContext(InsideStepContext);
}
