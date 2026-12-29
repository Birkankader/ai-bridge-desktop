import type { GitCommit } from '@/shared';

/** One row of the graph: where its commit stands and the lines that meet, leave or pass it. */
export interface GraphRow {
  lane: number;
  /** Lanes whose line comes down from the row above into this commit. */
  from: number[];
  /** Lanes a line leaves this commit for, one per parent. */
  to: number[];
  /** Lanes whose line only passes. */
  past: number[];
}

/**
 * The lines beside a history in `git log --topo-order`: a commit stands in the lane that waits for it,
 * or a new one; its first parent goes on in that lane, and every other parent in the lane that already
 * waits for it, or a free one. Lanes that wait for the same commit meet at it.
 */
export function commitGraph(commits: readonly Pick<GitCommit, 'sha' | 'parents'>[]): GraphRow[] {
  const lanes: (string | null)[] = [];
  const free = () => {
    const at = lanes.indexOf(null);
    return at < 0 ? lanes.length : at;
  };
  return commits.map(({ sha, parents }) => {
    const from = lanes.flatMap((waits, at) => (waits === sha ? [at] : []));
    const lane = from[0] ?? free();
    for (const at of from) lanes[at] = null;
    const past = lanes.flatMap((waits, at) => (waits === null ? [] : [at]));
    const to = parents.map((parent, i) => {
      const waiting = lanes.indexOf(parent);
      const at = waiting >= 0 ? waiting : i === 0 ? lane : free();
      lanes[at] = parent;
      return at;
    });
    while (lanes.length > 0 && lanes[lanes.length - 1] === null) lanes.pop();
    return { lane, from, to, past };
  });
}

/** One file of a commit's diff, cut out of what git printed. */
export interface FilePatch {
  path: string;
  /** The name it had before the commit renamed it. */
  before: string | null;
  kind: 'added' | 'deleted' | 'renamed' | 'changed';
  diff: string;
}

const unquoted = (name: string) => name.replace(/^"(.*)"$/, '$1').replace(/^[ab]\//, '');

export function filePatches(diff: string): FilePatch[] {
  return diff.split(/^(?=diff --git )/m).filter((part) => part.startsWith('diff --git ')).map((part) => {
    // Only the lines before the first hunk are git's own; a changed line may look like one of them.
    const head = part.split(/^@@ /m, 1)[0];
    const line = (start: string) => head.split('\n').find((each) => each.startsWith(start))?.slice(start.length).replace(/[\r\t]+$/, '');
    const renamed = line('rename to ');
    const after = line('+++ ');
    const old = line('--- ');
    // A binary or an empty file has no such lines: both names in the first line are the same then.
    const same = /^diff --git "?a\/(.*?)"? "?b\/\1"?\r?$/m.exec(head)?.[1];
    const path = renamed ? unquoted(renamed)
      : after && after !== '/dev/null' ? unquoted(after)
        : old && old !== '/dev/null' ? unquoted(old) : same ?? head.split('\n')[0].slice('diff --git '.length);
    return {
      path,
      before: renamed ? unquoted(line('rename from ') ?? '') : null,
      kind: renamed ? 'renamed' : line('new file mode') !== undefined ? 'added' : line('deleted file mode') !== undefined ? 'deleted' : 'changed',
      diff: part,
    };
  });
}
