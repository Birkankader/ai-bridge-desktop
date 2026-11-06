/**
 * The question an editor with unsaved changes asks before the Teams area moves away from it: its own
 * Back button and the tab row both ask here first. One editor is open at a time, so there is one
 * slot. An editor puts its question here while it has changes and takes it away when it has none.
 */
type Guard = () => Promise<boolean>;

let current: Guard | null = null;

/** Sets the question; the function returned takes it away again (only if it is still this one). */
export function setLeaveGuard(guard: Guard): () => void {
  current = guard;
  return () => {
    if (current === guard) current = null;
  };
}

/** Whether moving away may go ahead: true when nothing is unsaved, else the editor's answer. */
export function mayLeave(): Promise<boolean> {
  return current ? current() : Promise.resolve(true);
}
