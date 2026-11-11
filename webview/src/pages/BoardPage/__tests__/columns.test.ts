import { describe, expect, it } from 'vitest';
import type { JiraIssue, JiraTransition } from '@/shared';
import { OTHER_COLUMN, columnOf, columnsOf, issueUrl, placeIssues, requiredFields, transitionsInto } from '../columns';

const issue = (key: string, statusId: string, category: string): JiraIssue => ({
  id: key, key, fields: { summary: key, status: { id: statusId, name: `S${statusId}`, statusCategory: { key: category } } },
});
const transition = (id: string, toId: string, category: string, fields?: JiraTransition['fields']): JiraTransition => ({
  id, name: `T${id}`, to: { id: toId, name: `S${toId}`, statusCategory: { key: category } }, fields,
});

describe('board columns', () => {
  it('are the three status categories when no board is chosen', () => {
    const columns = columnsOf(null);
    expect(columns.map(column => column.category)).toEqual(['new', 'indeterminate', 'done']);
    const placed = placeIssues(columns, [issue('A-1', '1', 'new'), issue('A-2', '3', 'indeterminate'), issue('A-3', '1', 'new')]);
    expect(placed.get('category:new')!.map(each => each.key)).toEqual(['A-1', 'A-3']);
    expect(placed.get('category:indeterminate')!.map(each => each.key)).toEqual(['A-2']);
    expect(placed.get(OTHER_COLUMN)).toBeUndefined();
  });

  it('follow the board configuration, and an issue in no column is still shown', () => {
    const columns = columnsOf({
      id: 7,
      columnConfig: { columns: [
        { name: 'Backlog', statuses: [{ id: '1' }] },
        { name: 'Review', statuses: [{ id: '10' }, { id: '11' }] },
      ] },
    });
    expect(columns.map(column => column.name)).toEqual(['Backlog', 'Review']);
    const placed = placeIssues(columns, [issue('A-1', '11', 'indeterminate'), issue('A-2', '99', 'done')]);
    expect(placed.get('column:1')!.map(each => each.key)).toEqual(['A-1']);
    expect(placed.get(OTHER_COLUMN)!.map(each => each.key)).toEqual(['A-2']);
    expect(columnOf(columns, issue('A-3', '1', 'new'))).toBe('column:0');
  });

  it('a board that names no columns falls back to categories', () => {
    expect(columnsOf({ id: 1, columnConfig: { columns: [] } })).toHaveLength(3);
  });

  it('find the transitions into a column, never one to the status the issue is in', () => {
    const [todo, doing] = columnsOf(null);
    const list = [transition('11', '1', 'new'), transition('21', '3', 'indeterminate'), transition('31', '4', 'indeterminate')];
    expect(transitionsInto(doing, list, '1').map(each => each.id)).toEqual(['21', '31']);
    expect(transitionsInto(todo, list, '1')).toEqual([]);
    const review = columnsOf({ id: 1, columnConfig: { columns: [{ name: 'Review', statuses: [{ id: '4' }] }] } })[0];
    expect(transitionsInto(review, list, '1').map(each => each.id)).toEqual(['31']);
  });

  it('name the fields a transition screen requires', () => {
    expect(requiredFields(transition('1', '2', 'done', {
      resolution: { required: true, name: 'Resolution' },
      comment: { required: false, name: 'Comment' },
      customfield_1: { required: true },
    }))).toEqual(['Resolution', 'customfield_1']);
  });

  it('link an issue to its page under the context path', () => {
    expect(issueUrl('https://example.com/jira/', 'PRJ-1')).toBe('https://example.com/jira/browse/PRJ-1');
  });
});
