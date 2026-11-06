import { render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation, useNavigate } from 'react-router-dom';
import { vi } from 'vitest';
import {
  MessageType,
  type NativeSkillAddSkip,
  type NativeSkillDetail,
  type NativeSkillFile,
  type NativeSkillImportSkip,
  type NativeSkillList,
} from '@/shared';
import { TeamsPage } from '../TeamsPage';

/**
 * A core for the Skills tab's tests: skills with their own files, kept as the core keeps them, and
 * the refusals it gives (a digest that no longer matches, a field it names). Each test file mocks
 * `useBridge` with its own hoisted bridge and hands it here.
 */

export const STALE = "This skill's SKILL.md changed outside the app since it was opened. Open it again and repeat the change.";
export const FILE_STALE = 'This file changed outside the app since it was opened. Open it again and repeat the change.';

export const textOf = (skill: Pick<NativeSkillDetail, 'name' | 'description' | 'instructions'>) =>
  `---\nname: ${skill.name}\ndescription: ${skill.description}\n---\n\n${skill.instructions}\n`;

export interface Bridge {
  send: ReturnType<typeof vi.fn>;
  subscribe: ReturnType<typeof vi.fn>;
  isConnected: boolean;
}

export type Draft = Record<string, unknown> | Error;

export interface SkillsCore {
  skills: NativeSkillDetail[];
  /** The text of each skill's own text files: skill name, then path. */
  contents: Record<string, Record<string, string>>;
  /** What an app's or a plugin's skill was before the user's copy hid it. */
  hidden: Record<string, NativeSkillDetail>;
  /** A refusal for the next create or update of a skill. */
  refuse?: string;
  /** A refusal for the next write of a file. */
  refuseFile?: string;
  importAnswer: 'cancelled' | { skill: NativeSkillDetail; skipped: Array<{ path: string; reason: NativeSkillImportSkip }> };
  addAnswer: 'cancelled' | { added: Array<{ path: string; text: string }>; skipped: Array<{ name: string; reason: NativeSkillAddSkip }> };
  /** The model's draft, or a promise the test settles when it likes. */
  draft: Draft | Promise<Draft>;
  pushes: Map<string, () => void>;
  /** Writes a skill's file as another program would: new bytes and a new digest. */
  changeFileOutside: (skill: string, path: string, text: string) => void;
  /** Writes `SKILL.md` as another program would. */
  changeSkillOutside: (skill: string, patch: Partial<NativeSkillDetail>) => void;
}

let digests = 0;
const digest = (prefix: string) => `${prefix}-${++digests}`;

export function skill(name: string, patch: Partial<NativeSkillDetail> = {}): NativeSkillDetail {
  const base: NativeSkillDetail = {
    name, source: 'user', plugin: null, editable: true, path: `C:\\Users\\someone\\.ai-bridge\\skills\\${name}`,
    description: `Does ${name} work`, instructions: `Do ${name}.`, modelInvocable: true, userInvocable: true,
    argumentHint: null, allowedTools: [], problem: null, enabled: true, text: null, sha256: digest('sha'),
    replaces: null, files: [], limits: { files: 64, depth: 4, fileBytes: 128 * 1024, skillBytes: 48 * 1024 },
  };
  const made = { ...base, ...patch };
  if (patch.text === undefined && made.text === null) made.text = textOf(made);
  return made;
}

export const textFile = (path: string, text: string): NativeSkillFile => ({
  path, bytes: new TextEncoder().encode(text).length, text: true, tooLarge: false, sha256: digest('file'),
});

export function createSkillsCore(bridge: Bridge): SkillsCore {
  digests = 0;
  const core: SkillsCore = {
    skills: [],
    contents: {},
    hidden: {},
    importAnswer: 'cancelled',
    addAnswer: 'cancelled',
    draft: { name: null, description: null, instructions: '', argumentHint: null },
    pushes: new Map(),
    changeFileOutside: (name, path, text) => {
      core.contents[name] = { ...(core.contents[name] ?? {}), [path]: text };
      setFiles(name, files => files.map(file => (file.path === path ? textFile(path, text) : file)));
    },
    changeSkillOutside: (name, patch) => {
      core.skills = core.skills.map(item => (item.name === name ? { ...item, ...patch, sha256: digest('sha') } : item));
    },
  };

  const list = (): NativeSkillList => ({
    folder: 'C:\\Users\\someone\\.ai-bridge\\skills',
    notice: null,
    skills: core.skills.map(item => ({
      name: item.name, description: item.description, enabled: item.enabled, problem: item.problem,
      modelInvocable: item.modelInvocable, userInvocable: item.userInvocable, argumentHint: item.argumentHint,
      allowedTools: item.allowedTools, files: item.files.length, source: item.source, plugin: item.plugin,
      bundled: item.source === 'app',
    })),
  });

  const find = (name: string) => {
    const found = core.skills.find(item => item.name === name);
    if (!found) throw new Error(`No skill is named ${name}.`);
    return found;
  };

  function setFiles(name: string, change: (files: NativeSkillFile[]) => NativeSkillFile[]) {
    core.skills = core.skills.map(item => (item.name === name ? { ...item, files: change(item.files) } : item));
  }

  const write = (name: string, payload: Record<string, unknown>, base: Partial<NativeSkillDetail>): NativeSkillDetail => {
    const fields = typeof payload.raw === 'string'
      ? { description: 'From text', instructions: payload.raw.split('---\n').pop()?.trim() ?? '', text: payload.raw }
      : {
        description: payload.description as string,
        instructions: payload.instructions as string,
        modelInvocable: payload.modelInvocable !== false,
        userInvocable: payload.userInvocable !== false,
        argumentHint: (payload.argumentHint ?? null) as string | null,
        allowedTools: (payload.allowedTools ?? []) as string[],
        text: undefined,
      };
    const saved = skill(name, { ...base, ...fields, problem: null, source: 'user', plugin: null, editable: true, path: `C:\\Users\\someone\\.ai-bridge\\skills\\${name}` } as Partial<NativeSkillDetail>);
    if (fields.text === undefined) saved.text = textOf(saved);
    return saved;
  };

  bridge.subscribe.mockReset();
  bridge.subscribe.mockImplementation((type: string, handler: () => void) => {
    core.pushes.set(type, handler);
    return () => core.pushes.delete(type);
  });
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string, payload: Record<string, unknown> = {}) => {
    const name = payload.name as string;
    switch (type) {
      case MessageType.GET_NATIVE_SKILLS: return list();
      case MessageType.SET_NATIVE_SKILL_ENABLED:
        core.skills = core.skills.map(item => (item.name === name ? { ...item, enabled: payload.enabled as boolean } : item));
        return list();
      case MessageType.GET_NATIVE_SKILL: return find(name);
      case MessageType.CREATE_NATIVE_SKILL: {
        if (core.refuse) throw new Error(core.refuse);
        const existing = core.skills.find(item => item.name.toLowerCase() === name.toLowerCase());
        if (existing?.source === 'user') throw new Error(`[field name] You already have a skill named ${name}.`);
        const replaces = existing ? (existing.source === 'app' ? { source: 'app' as const } : { source: 'plugin' as const, plugin: existing.plugin ?? '' }) : null;
        if (existing) core.hidden[name] = existing;
        const saved = write(name, payload, { replaces });
        core.skills = existing ? core.skills.map(item => (item.name === name ? saved : item)) : [...core.skills, saved];
        return { skill: saved, skills: list(), replaces };
      }
      case MessageType.UPDATE_NATIVE_SKILL: {
        const current = find(name);
        if (payload.baseDigest !== current.sha256) throw new Error(STALE);
        if (core.refuse) throw new Error(core.refuse);
        const to = (payload.newName as string | undefined) ?? name;
        const saved = write(to, payload, { replaces: current.replaces, enabled: current.enabled, files: current.files });
        core.skills = core.skills.map(item => (item.name === name ? saved : item));
        if (to !== name) {
          core.contents[to] = core.contents[name] ?? {};
          delete core.contents[name];
        }
        return { skill: saved, skills: list(), replaces: saved.replaces, ...(to !== name ? { renamed: { from: name, to } } : {}) };
      }
      case MessageType.DELETE_NATIVE_SKILL: {
        const current = find(name);
        if (payload.baseDigest !== undefined && payload.baseDigest !== current.sha256) throw new Error(STALE);
        const back = core.hidden[name];
        delete core.hidden[name];
        core.skills = back ? core.skills.map(item => (item.name === name ? back : item)) : core.skills.filter(item => item.name !== name);
        return { skills: list(), restored: back ? (back.source === 'app' ? { source: 'app' } : { source: 'plugin', plugin: back.plugin }) : null };
      }
      case MessageType.IMPORT_NATIVE_SKILL: {
        if (core.importAnswer === 'cancelled') return { status: 'cancelled' };
        core.skills = [...core.skills, core.importAnswer.skill];
        return { status: 'ok', skill: core.importAnswer.skill, skills: list(), replaces: null, skipped: core.importAnswer.skipped };
      }
      case MessageType.GET_NATIVE_SKILL_FILE: {
        const path = payload.path as string;
        const file = find(name).files.find(item => item.path === path);
        const content = core.contents[name]?.[path];
        if (!file || content === undefined) throw new Error(`${path} is not a text file of ${name}.`);
        return { name, path, content, sha256: file.sha256, bytes: file.bytes };
      }
      case MessageType.UPDATE_NATIVE_SKILL_FILE: {
        const path = payload.path as string;
        const current = find(name);
        const file = current.files.find(item => item.path === path);
        if (file && payload.baseDigest !== undefined && payload.baseDigest !== file.sha256) throw new Error(FILE_STALE);
        if (file && payload.content !== undefined && payload.baseDigest === undefined) throw new Error(`${path} is already there.`);
        if (core.refuseFile) throw new Error(core.refuseFile);
        const to = (payload.newPath as string | undefined) ?? path;
        const text = (payload.content as string | undefined) ?? core.contents[name]?.[path] ?? '';
        const written = file && payload.content === undefined
          ? { ...file, path: to }
          : textFile(to, text);
        const files = current.files.filter(item => item.path !== path);
        setFiles(name, () => [...files, written]);
        const texts = { ...(core.contents[name] ?? {}) };
        delete texts[path];
        if (written.text) texts[to] = text;
        core.contents[name] = texts;
        return { skill: find(name), file: { path: to, sha256: written.sha256 } };
      }
      case MessageType.DELETE_NATIVE_SKILL_FILE: {
        const path = payload.path as string;
        const file = find(name).files.find(item => item.path === path);
        if (file && payload.baseDigest !== undefined && payload.baseDigest !== file.sha256) throw new Error(FILE_STALE);
        setFiles(name, files => files.filter(item => item.path !== path));
        return { skill: find(name) };
      }
      case MessageType.ADD_NATIVE_SKILL_FILES: {
        if (core.addAnswer === 'cancelled') return { status: 'cancelled' };
        const folder = payload.folder as string;
        const added = core.addAnswer.added.map(item => ({ ...item, path: `${folder}/${item.path}` }));
        for (const item of added) {
          core.contents[name] = { ...(core.contents[name] ?? {}), [item.path]: item.text };
          setFiles(name, files => [...files, textFile(item.path, item.text)]);
        }
        return { status: 'ok', added: added.map(item => item.path), skipped: core.addAnswer.skipped, skill: find(name) };
      }
      case MessageType.WRITE_NATIVE_SKILL_DRAFT:
      case MessageType.WRITE_NATIVE_AGENT_DRAFT: {
        const answer = await core.draft;
        if (answer instanceof Error) throw answer;
        return answer;
      }
      case MessageType.OPEN_FILE:
      case MessageType.REVEAL_PATH:
        return {};
      default:
        throw new Error(`unexpected ${type}`);
    }
  });
  return core;
}

function Where() {
  const navigate = useNavigate();
  return (
    <>
      <p data-testid="where">{useLocation().pathname}</p>
      {/* A way out that does not ask, as the rail and the palette are. */}
      <button type="button" onClick={() => navigate('/sessions/new')}>Go to a chat</button>
    </>
  );
}

export function renderSkills(path = '/skills', state?: unknown) {
  return render(
    <MemoryRouter initialEntries={[{ pathname: path, state }]}>
      <Where />
      <Routes>
        <Route path="/teams/*" element={<TeamsPage />} />
        <Route path="/agents/*" element={<TeamsPage />} />
        <Route path="/skills/*" element={<TeamsPage />} />
        <Route path="/sessions/*" element={<p>A chat</p>} />
      </Routes>
    </MemoryRouter>,
  );
}

export const where = () => screen.getByTestId('where').textContent;

export const sentOf = (bridge: Bridge) => (type: MessageType) =>
  bridge.send.mock.calls.filter(call => call[0] === type).map(call => call[1] as Record<string, unknown>);

/** A path inside a translated sentence is set apart for right-to-left text. */
export const isolated = (text: string) => `\u2068${text}\u2069`;
