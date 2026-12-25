/**
 * The Ledger look draws the rows of the session rail in an order of its own (styles/ledger/surface.css).
 * A row that came later and had no rule there got the browser's own order, 0, and Voice control stood
 * above New chat. Every row without a rule now stands after the pages and before the search.
 */
import { describe, expect, it } from 'vitest';
import surface from '../../styles/ledger/surface.css?raw';

const RAIL = "html.ledger [data-testid='rail-chat'] > div:first-child > ";

/** The order each rule of the rail's rows sets, by the end of its selector. */
const orders = new Map(surface.split('\n')
  .filter((line) => line.startsWith(RAIL))
  .map((line) => [line.slice(RAIL.length, line.indexOf(' {')), Number(/order: (-?\d+);/.exec(line)?.[1])] as const));

describe('the rows of the rail in the Ledger look', () => {
  it('puts a row it has no rule for after the pages and before the search', () => {
    const known = [...orders].filter(([row]) => row !== '*' && row !== '.group\\/search').map(([, order]) => order);
    expect(known.length).toBeGreaterThan(4);
    expect(orders.get('*')).toBeGreaterThan(Math.max(...known));
    expect(orders.get('.group\\/search')).toBeGreaterThan(orders.get('*') ?? Infinity);
  });
});
