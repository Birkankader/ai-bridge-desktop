import { glyphColorsFor } from '@/workspaces/projectTags';

interface Props {
  /** How many projects the workspace spans; the glyph's two squares take the first two colours. */
  projectCount?: number;
  size?: number;
  /** The outline of the front square, so it reads against whatever it sits on. */
  outline?: string;
  className?: string;
}

/**
 * The workspace glyph (workspaces-brief.md): two overlapping rounded squares, the
 * back one in the second project's colour and the front one, with a light
 * outline, in the main project's.
 */
export function WorkspaceGlyph({ projectCount = 2, size = 18, outline = 'var(--surface-sunken)', className }: Props) {
  const { back, front } = glyphColorsFor(projectCount);
  return (
    <svg width={size} height={size} viewBox="0 0 18 18" aria-hidden="true" className={className} style={{ flex: 'none' }}>
      <rect x="6" y="1.5" width="10.5" height="10.5" rx="3" fill={back} />
      <rect x="1.5" y="6" width="10.5" height="10.5" rx="3" fill={front} style={{ stroke: outline }} strokeWidth="1.5" />
    </svg>
  );
}
