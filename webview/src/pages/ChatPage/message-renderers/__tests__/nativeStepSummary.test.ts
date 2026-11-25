import { describe, expect, it } from 'vitest';
import type { NativeToolProjection } from '@/types';
import { describeNativeToolStep, describeToolStep, projectRelativePath } from '../stepSummary';
import type { ToolUseBlockDto } from '@/dto/message/ContentBlockDto';

const PROJECT = 'C:/work/app';

function native(name: string, args: Record<string, unknown> = {}, extra: Partial<NativeToolProjection> = {}): NativeToolProjection {
  return { toolCallId: 'call', name, arguments: args, status: 'done', ...extra };
}

describe('native steps speak human', () => {
  it('names the action and the project-relative path, never the raw tool name', () => {
    const read = describeNativeToolStep({ tool: native('read_file', { path: `${PROJECT}/src/math.js` }), workingDirectory: PROJECT });
    expect(read).toMatchObject({ sentence: 'read', target: 'src/math.js', targetTitle: `${PROJECT}/src/math.js` });

    const edit = describeNativeToolStep({
      tool: native('edit_file', { path: `${PROJECT}/src/math.js` }, { preview: { path: `${PROJECT}/src/math.js`, before: 'a\n', after: 'a\nb\n' } }),
      workingDirectory: PROJECT,
    });
    expect(edit).toMatchObject({ sentence: 'edit', target: 'src/math.js' });
    expect(edit.stat).toEqual({ added: 1, removed: 0 });

    const search = describeNativeToolStep({ tool: native('search_files', { query: 'add', path: PROJECT }), workingDirectory: PROJECT });
    expect(search).toMatchObject({ sentence: 'grep', target: 'add', targetTitle: expect.any(String) });

    const list = describeNativeToolStep({ tool: native('list_files', { path: PROJECT }), workingDirectory: PROJECT });
    expect(list).toMatchObject({ sentence: 'list', target: '.' });

    // An outline names its file, the name it was narrowed to and how many definitions it listed.
    const outline = describeNativeToolStep({
      tool: native('list_symbols', { path: `${PROJECT}/src/Map.java`, name: 'render' }, { result: { content: '', symbolCount: 3 } }),
      workingDirectory: PROJECT,
    });
    expect(outline).toMatchObject({
      sentence: 'list',
      target: 'src/Map.java',
      detail: 'render',
      result: { kind: 'text', key: 'results', values: { count: 3 } },
    });

    // A name looked up across the project names the name, where, and what it found.
    const definitions = describeNativeToolStep({
      tool: native('find_definitions', { name: 'render', path: `${PROJECT}/src` }, { result: { content: '', symbolCount: 2, referenceCount: 9 } }),
      workingDirectory: PROJECT,
    });
    expect(definitions).toMatchObject({
      icon: 'search',
      sentence: 'grep',
      target: 'render',
      detail: 'src',
      result: { kind: 'text', key: 'results', values: { count: 2 } },
    });
    // A search by meaning names the question, where, and how many pieces it listed.
    const meaning = describeNativeToolStep({
      tool: native('search_code', { query: 'where tiles are evicted', path: `${PROJECT}/src` }, { result: { content: '', resultCount: 8, indexing: false } }),
      workingDirectory: PROJECT,
    });
    expect(meaning).toMatchObject({
      icon: 'search',
      sentence: 'grep',
      target: 'where tiles are evicted',
      detail: 'src',
      result: { kind: 'text', key: 'results', values: { count: 8 } },
    });
    // A search of earlier chats names the query and how many turns came back.
    const chats = describeNativeToolStep({
      tool: native('search_chats', { query: 'tile cache error' }, { result: { query: 'tile cache error', results: [{ chatId: 'a' }, { chatId: 'b' }], read: { chats: 2, turns: 9 } } }),
      workingDirectory: PROJECT,
    });
    expect(chats).toMatchObject({
      icon: 'search',
      sentence: 'grep',
      target: 'tile cache error',
      result: { kind: 'text', key: 'results', values: { count: 2 } },
    });
    const uses = describeNativeToolStep({
      tool: native('find_references', { name: 'render', glob: '*.java' }, { result: { content: '', referenceCount: 9 } }),
      workingDirectory: PROJECT,
    });
    expect(uses).toMatchObject({ target: 'render', detail: '*.java', result: { values: { count: 9 } } });
    const map = describeNativeToolStep({
      tool: native('map_project', {}, { result: { content: '', fileCount: 30 } }),
      workingDirectory: PROJECT,
    });
    expect(map).toMatchObject({ sentence: 'list', target: '.', result: { kind: 'text', key: 'files', values: { count: 30 } } });

    const command = describeNativeToolStep({ tool: native('run_command', { command: 'node test.js' }), workingDirectory: PROJECT });
    expect(command).toMatchObject({ sentence: 'bash', target: 'node test.js' });

    const staged = describeNativeToolStep({ tool: native('git_add', { paths: ['src/a.ts', 'src/b.ts'] }), workingDirectory: PROJECT });
    expect(staged).toMatchObject({ sentence: 'stage', target: 'src/a.ts, src/b.ts' });
    const committed = describeNativeToolStep({
      tool: native('git_commit', { message: 'fix: add toplama\n\nWhy: the sum was wrong' }),
      workingDirectory: PROJECT,
    });
    expect(committed).toMatchObject({ sentence: 'commit', target: 'fix: add toplama' });
    const branch = describeNativeToolStep({ tool: native('git_create_branch', { branch: 'feature/x' }), workingDirectory: PROJECT });
    expect(branch).toMatchObject({ sentence: 'createBranch', target: 'feature/x' });
    const switched = describeNativeToolStep({ tool: native('git_switch', { branch: 'main' }), workingDirectory: PROJECT });
    expect(switched).toMatchObject({ sentence: 'switchBranch', target: 'main' });
  });

  it('shows an outside path shortened with the whole path as its tooltip', () => {
    const step = describeNativeToolStep({ tool: native('read_file', { path: 'D:/elsewhere/deep/dir/notes.md' }), workingDirectory: PROJECT });
    expect(step.target).toBe('…/dir/notes.md');
    expect(step.targetTitle).toBe('D:/elsewhere/deep/dir/notes.md');
  });

  it('speaks in the tense the call\'s status asks for', () => {
    const edit = (status: NativeToolProjection['status']) => describeNativeToolStep({
      tool: native('edit_file', { path: `${PROJECT}/src/math.js` }, {
        status,
        preview: { path: `${PROJECT}/src/math.js`, before: 'a\n', after: 'a\nb\n' },
      }),
      workingDirectory: PROJECT,
    }).sentence;
    // While it runs: continuous. Once it did: past. When it did not: base form.
    expect(edit('running')).toBe('editActive');
    expect(edit('done')).toBe('edit');
    expect(edit('error')).toBe('editBase');
    expect(edit('declined')).toBe('editBase');
    // A call that never started (a hook refused it) did not run either: base form, and the row
    // says "Not started" instead of claiming it is still going.
    expect(edit('not_started')).toBe('editBase');
    expect(describeNativeToolStep({
      tool: native('run_command', { command: 'echo forbidden' }, { status: 'not_started' }),
      workingDirectory: PROJECT,
    }).result).toEqual({ kind: 'notStarted' });
    // A call with no result is not running once the turn ended (Stop pressed while a hook ran,
    // or a restart left it behind): base form, "No result", not "Listing …".
    expect(edit('unknown')).toBe('editBase');

    const verb = (name: string, args: Record<string, unknown>, status: NativeToolProjection['status']) =>
      describeNativeToolStep({ tool: native(name, args, { status }), workingDirectory: PROJECT }).sentence;
    expect(verb('read_file', { path: 'a' }, 'running')).toBe('readActive');
    expect(verb('list_files', { path: '.' }, 'running')).toBe('listActive');
    expect(verb('search_files', { query: 'x' }, 'running')).toBe('grepActive');
    expect(verb('run_command', { command: 'node test.js' }, 'running')).toBe('bashActive');
    expect(verb('write_file', { path: 'a' }, 'running')).toBe('writeActive');
    expect(verb('git_status', {} as Record<string, unknown>, 'running')).toBe('gitActive');
    expect(verb('git_add', { paths: ['a', 'b'] }, 'running')).toBe('stageActive');
    expect(verb('git_add', { paths: ['a'] }, 'done')).toBe('stage');
    expect(verb('git_add', { paths: ['a'] }, 'error')).toBe('stageFailed');
    expect(verb('git_commit', { message: 'fix: add toplama' }, 'running')).toBe('commitActive');
    expect(verb('git_commit', { message: 'fix: add toplama' }, 'done')).toBe('commit');
    expect(verb('git_commit', { message: 'fix: add toplama' }, 'error')).toBe('commitFailed');
    expect(verb('git_create_branch', { branch: 'feature/x' }, 'running')).toBe('createBranchActive');
    expect(verb('git_create_branch', { branch: 'feature/x' }, 'error')).toBe('createBranchFailed');
    expect(verb('git_switch', { branch: 'main' }, 'running')).toBe('switchBranchActive');
    expect(verb('git_switch', { branch: 'main' }, 'error')).toBe('switchBranchFailed');
    expect(verb('web_fetch', { url: 'https://example.com' }, 'running')).toBe('webFetchActive');
    expect(verb('web_fetch', { url: 'https://example.com' }, 'error')).toBe('webFetchFailed');
    expect(verb('web_search', { query: 'rust serde' }, 'running')).toBe('webSearchActive');
    expect(verb('web_search', { query: 'rust serde' }, 'done')).toBe('webSearch');
    expect(verb('web_search', { query: 'rust serde' }, 'error')).toBe('webSearchFailed');
    expect(verb('web_search', { query: 'rust serde' }, 'declined')).toBe('webSearchBase');
    // A command that did not run says so instead of reading as if it had started.
    expect(verb('run_command', { command: 'node test.js' }, 'error')).toBe('bashFailed');
    expect(verb('run_command', { command: 'node test.js' }, 'declined')).toBe('bashFailed');
    // A background process is started, not run: it keeps running after the turn.
    expect(verb('start_process', { command: 'npm run dev' }, 'running')).toBe('startProcessActive');
    expect(verb('start_process', { command: 'npm run dev' }, 'done')).toBe('startProcess');
    expect(verb('start_process', { command: 'npm run dev' }, 'error')).toBe('startProcessFailed');
    expect(verb('start_process', { command: 'npm run dev' }, 'declined')).toBe('startProcessFailed');
    expect(verb('search_files', { query: 'x' }, 'error')).toBe('grepBase');
    expect(verb('list_files', { path: '.' }, 'declined')).toBe('listBase');
    expect(verb('list_symbols', { path: 'a.rs' }, 'running')).toBe('listActive');
    expect(verb('Service · update_record', {} as Record<string, unknown>, 'running')).toBe('mcpActive');
    expect(verb('some_new_tool', {} as Record<string, unknown>, 'error')).toBe('genericBase');
  });

  it('writes an MCP call as "server › tool"', () => {
    const step = describeNativeToolStep({ tool: native('Service · update_record') });
    expect(step.target).toBe('Service › update_record');
    expect(step.sentence).toBe('mcp');
  });

  it('lists a web search as its query and counts its results', () => {
    const step = describeNativeToolStep({
      tool: native('web_search', { query: 'rust serde' }, {
        result: { provider: 'exa', query: 'rust serde', results: [{ title: 'A', url: 'https://a.test' }, { title: 'B', url: 'https://b.test' }] },
      }),
      workingDirectory: PROJECT,
    });
    expect(step).toMatchObject({ icon: 'globe', sentence: 'webSearch', target: 'rust serde' });
    expect(step.result).toEqual({ kind: 'text', key: 'results', values: { count: 2 } });
    // No results is still a completed call, with a zero count rather than an error.
    const empty = describeNativeToolStep({ tool: native('web_search', { query: 'nothing' }, {
      result: { provider: 'exa', query: 'nothing', results: [] },
    }) });
    expect(empty.result).toEqual({ kind: 'text', key: 'results', values: { count: 0 } });
  });

  it('names an offer of a new chat by the title the model gave it', () => {
    const step = describeNativeToolStep({ tool: native('offer_new_chat', { title: 'Fix the login page' }) });
    expect(step.target).toBe('Fix the login page');
    expect(describeNativeToolStep({ tool: native('offer_new_chat') }).target).toBe('offer_new_chat');
  });

  it('counts the tasks a merge brought together, and says when it failed', () => {
    const merged = describeNativeToolStep({ tool: native('merge_task_results', { task_ids: ['a', 'b', 'c'] }) });
    expect(merged).toMatchObject({ sentence: 'mergeTasks', target: '3' });
    expect(describeNativeToolStep({ tool: native('merge_task_results', { task_ids: ['a'] }, { status: 'error' }) }).sentence).toBe('mergeTasksFailed');
  });
});

describe('memory steps', () => {
  it('say what was saved or removed by key, and when it was not', () => {
    expect(describeNativeToolStep({ tool: native('set_memory', { key: 'tone', text: 'x' }) })).toMatchObject({ sentence: 'saveMemory', target: 'tone' });
    expect(describeNativeToolStep({ tool: native('set_memory', { key: 'tone' }, { status: 'error' }) }).sentence).toBe('saveMemoryFailed');
    expect(describeNativeToolStep({ tool: native('delete_memory', { key: 'tone' }) })).toMatchObject({ sentence: 'deleteMemory', target: 'tone' });
    expect(describeNativeToolStep({ tool: native('delete_memory', { key: 'tone' }, { status: 'error' }) }).sentence).toBe('deleteMemoryFailed');
  });
});

describe('projectRelativePath', () => {
  it('is the project-relative path inside the project, "." at its root, and a short hint outside', () => {
    expect(projectRelativePath('C:/work/app/src/a.ts', 'c:\\work\\app')).toBe('src/a.ts');
    expect(projectRelativePath('C:/work/app', 'C:/work/app')).toBe('.');
    expect(projectRelativePath('D:/x/y/z/w.md', 'C:/work/app')).toBe('…/z/w.md');
    expect(projectRelativePath('src/a.ts', null)).toBe('src/a.ts');
  });
});

describe('Claude steps keep their own wording', () => {
  it('still says "Read math.js" with the directory beside it', () => {
    const summary = describeToolStep({
      toolUse: { type: 'tool_use', id: 't', name: 'Read', input: { file_path: `${PROJECT}/src/math.js` } } as ToolUseBlockDto,
      status: 'success',
      workingDirectory: PROJECT,
    });
    expect(summary).toMatchObject({ sentence: 'read', target: 'math.js', detail: 'src' });
  });
});
