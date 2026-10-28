import type { CSSProperties } from 'react';
import { projectTagColor } from '@/workspaces/projectTags';
import { cn } from '@/utils/cn';

interface Props {
  /** The project's name as the tag shows it. */
  name: string;
  /** The project's place in the stable colour order. */
  colorIndex: number;
  /** The full path, for the tooltip. */
  title?: string;
  className?: string;
}

/**
 * A project's tag (workspaces-brief.md, `.ptag`): its name on a soft tint, with a
 * small square in the same ink. The colour comes from the project's position in
 * its workspace, so it is the same in the rail, the header, the steps and the menus.
 */
export function ProjectTag({ name, colorIndex, title, className }: Props) {
  const color = projectTagColor(colorIndex);
  const style: CSSProperties = { color: color.fg, backgroundColor: color.bg };
  return (
    <span
      data-project-tag={name}
      title={title}
      style={style}
      className={cn(
        'inline-flex h-5 max-w-full shrink-0 items-center gap-[5px] whitespace-nowrap rounded-md px-[7px] text-[0.9615rem] font-semibold leading-none',
        className,
      )}
    >
      <span aria-hidden="true" className="h-[7px] w-[7px] shrink-0 rounded-[2px] bg-current" />
      <span className="truncate" dir="auto">{name}</span>
    </span>
  );
}
