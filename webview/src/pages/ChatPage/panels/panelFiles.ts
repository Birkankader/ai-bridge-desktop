/** Small path and language helpers shared by the file panel and its viewer. */

export interface DirEntry {
  name: string;
  path: string;
  isDirectory: boolean;
}

/** A project-relative path appended to a folder, always with forward slashes. */
export function joinPath(directory: string, name: string): string {
  return directory ? `${directory}/${name}` : name;
}

/** The absolute path of a project-relative one, in the working directory's own form. */
export function absolutePath(workingDirectory: string, relative: string): string {
  const root = workingDirectory.replace(/[\\/]+$/, '');
  return `${root}/${relative.replace(/\\/g, '/')}`;
}

const LANGUAGES: Record<string, string> = {
  ts: 'typescript',
  tsx: 'tsx',
  js: 'javascript',
  jsx: 'jsx',
  mjs: 'javascript',
  cjs: 'javascript',
  json: 'json',
  jsonc: 'jsonc',
  md: 'markdown',
  markdown: 'markdown',
  css: 'css',
  scss: 'scss',
  html: 'html',
  htm: 'html',
  xml: 'xml',
  svg: 'xml',
  yml: 'yaml',
  yaml: 'yaml',
  toml: 'toml',
  rs: 'rust',
  py: 'python',
  go: 'go',
  java: 'java',
  kt: 'kotlin',
  kts: 'kotlin',
  c: 'c',
  h: 'c',
  cpp: 'cpp',
  cc: 'cpp',
  hpp: 'cpp',
  cs: 'csharp',
  sh: 'shellscript',
  bash: 'shellscript',
  zsh: 'shellscript',
  ps1: 'powershell',
  psm1: 'powershell',
  sql: 'sql',
  rb: 'ruby',
  php: 'php',
  swift: 'swift',
  lua: 'lua',
  dockerfile: 'docker',
  diff: 'diff',
  patch: 'diff',
};

/** The Shiki language of a file, from its name; `text` when it has no known one. */
export function languageOf(path: string): string {
  const name = path.split('/').pop() ?? path;
  const lower = name.toLowerCase();
  if (lower === 'dockerfile') return 'docker';
  const extension = lower.includes('.') ? lower.split('.').pop() ?? '' : '';
  return LANGUAGES[extension] ?? 'text';
}
