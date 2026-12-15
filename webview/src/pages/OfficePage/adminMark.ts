/**
 * The small crown that marks an office admin's name: on the name over their head in the room, and in
 * the list of people.
 */

/** The crown as a path in a 16 by 16 box, filled with the current colour. */
export const CROWN_PATH = 'M2.6 12.3h10.8v1.5H2.6zM2 4.9l3.4 2.9L8 2.6l2.6 5.2L14 4.9l-1.1 6.3H3.1z';

/** The crown as an element for a label the room builds itself, outside React. */
export function crownMark(): SVGSVGElement {
  const namespace = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(namespace, 'svg');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('aria-hidden', 'true');
  const path = document.createElementNS(namespace, 'path');
  path.setAttribute('d', CROWN_PATH);
  path.setAttribute('fill', 'currentColor');
  svg.append(path);
  return svg;
}
