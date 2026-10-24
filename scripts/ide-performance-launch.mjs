// Isolated, packaged Windows IDE benchmark. Run via build.sh ide-perf-launch.
// This owns only its spawned IDE handle. It never kills a PID read from disk.
import { spawn, execFile } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { createWriteStream } from 'node:fs';
import { mkdir, readFile, writeFile, readdir, stat, lstat, realpath, rename, open, unlink } from 'node:fs/promises';
import { createServer, createConnection } from 'node:net';
import { homedir } from 'node:os';
import { dirname, resolve, join, relative, isAbsolute, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
// JBR's daemon uses Unix-domain socket names even on Windows. Keep the sandbox
// short: repository paths can exceed that socket path limit before IDE startup.
const runsRoot = join(homedir(), '.abperf');
const exec = promisify(execFile);
const slash = path => path.replaceAll('\\', '/');
const json = value => JSON.stringify(value, null, 2) + '\n';
const help = `Usage: bash ./scripts/build.sh ide-perf-launch <mode> [options]
  --prepare [--run-id ID] [--plugin ZIP] [--ide DIR] [--debug-port PORT]
      Create a NEW isolated profile and fixture project. Never opens an IDE.
  --launch --run-id ID
      Launch the prepared IDE; keep this broker running while measuring.
  --update-plugin --run-id ID [--plugin ZIP]
      Replace only this stopped sandbox's plugin; retain its profile and old package.
  --stop --run-id ID
      Ask the live broker to stop only the IDE process handle that it owns.
  --status --run-id ID
      Print recorded paths and lifecycle state (not a liveness guarantee).
Defaults: newest build/distributions ZIP; installed IntelliJ IDEA 2026.2.2;
          JCEF port 9231. Results/profile live in HOME/.abperf/ID.
Each prepare refuses an existing ID. Launch reuses that profile for warm runs.
User settings, credentials and environment values are not copied into it.
The real backend still follows its normal Windows registry environment policy.
`;

function parseArgs(args) {
  if (args.includes('--help') || args.includes('-h')) return { help: true };
  const options = {};
  for (let index = 0; index < args.length; index++) {
    const key = args[index];
    if (['--prepare', '--launch', '--update-plugin', '--stop', '--status'].includes(key)) {
      if (options.mode) throw new Error('Choose exactly one mode.');
      options.mode = key.slice(2);
    } else if (['--run-id', '--plugin', '--ide', '--debug-port'].includes(key)) {
      const value = args[++index];
      if (!value || value.startsWith('--')) throw new Error(`Missing value for ${key}`);
      if (options[key]) throw new Error(`Duplicate option: ${key}`);
      options[key] = value;
    } else throw new Error(`Unknown option: ${key}`);
  }
  if (!options.mode) throw new Error('Choose --prepare, --launch, --update-plugin, --stop or --status.');
  if (options.mode !== 'prepare' && (['--ide', '--debug-port'].some(key => options[key])
    || (options['--plugin'] && options.mode !== 'update-plugin'))) {
    throw new Error('IDE and port are fixed at --prepare time; --plugin also works with --update-plugin.');
  }
  const id = options['--run-id'] ?? (options.mode === 'prepare'
    ? `run-${Date.now().toString(36)}-${randomUUID().slice(0, 8)}` : '');
  if (!/^[a-zA-Z0-9][a-zA-Z0-9_-]{0,23}$/.test(id) || /^(con|prn|aux|nul|com[0-9]|lpt[0-9])$/i.test(id)) {
    throw new Error('Use a simple, non-reserved --run-id of at most 24 characters (letters, digits, dash, underscore).');
  }
  return { ...options, id };
}

function inside(base, path) {
  const rel = relative(base, path);
  return rel === '' || (!isAbsolute(rel) && rel !== '..' && !rel.startsWith(`..${sep}`));
}

async function save(path, value) { await writeFile(path, json(value), 'utf8'); }

async function assertOwnedSandbox(manifest, runDir, runId) {
  if (manifest.schema !== 1 || manifest.runId !== runId || manifest.runDir !== runDir
    || manifest.properties !== join(runDir, 'idea.properties') || manifest.vmFile !== join(runDir, 'idea.vmoptions')
    || !Number.isInteger(manifest.debugPort) || manifest.debugPort < 1024 || manifest.debugPort > 65535
    || typeof manifest.plugin !== 'string' || !inside(runDir, manifest.plugin)
    || !/^[a-f0-9]{64}$/.test(manifest.pluginSha256 ?? '')) {
    throw new Error('Manifest does not match this sandbox.');
  }
  const paths = [runsRoot, runDir];
  for (const name of ['config', 'system', 'plugins', 'log', 'project', 'home', 'temp', 'fixture']) {
    const expected = join(runDir, name);
    if (manifest.dirs?.[name] !== expected) throw new Error(`Unexpected sandbox ${name} path.`);
    paths.push(expected);
  }
  // A junction/symlink must not redirect a package replacement into another profile.
  for (const path of paths) {
    const info = await lstat(path);
    if (!info.isDirectory() || info.isSymbolicLink() || (await realpath(path)).toLowerCase() !== path.toLowerCase()) {
      throw new Error('Sandbox directories must be real, owned directories without path redirection.');
    }
  }
}

async function withProfileLock(runDir, work) {
  const lockPath = join(runDir, '.operation.lock');
  const handle = await open(lockPath, 'wx').catch(error => {
    if (error.code === 'EEXIST') throw new Error('Another launch/update owns this profile, or an interrupted operation needs inspection.');
    throw error;
  });
  try { return await work(); }
  finally { await handle.close(); await unlink(lockPath); }
}

async function assertStopped(manifest) {
  const state = JSON.parse(await readFile(join(manifest.runDir, 'process.json'), 'utf8'));
  if (state.runId !== manifest.runId || state.status !== 'exited' || !state.exitedAt
    || state.project !== manifest.dirs.project || state.debugPort !== manifest.debugPort) {
    throw new Error('Plugin update requires this sandbox to have exited through its owning broker.');
  }
  for (const pid of [state.idePid, state.brokerPid]) {
    if (!Number.isInteger(pid) || pid <= 0) throw new Error('Invalid recorded sandbox process.');
    try { process.kill(pid, 0); }
    catch (error) { if (error.code === 'ESRCH') continue; throw error; }
    // Even a reused PID is rejected conservatively. This is a probe, never a kill.
    throw new Error('A recorded IDE/broker PID still exists; refusing to replace a running package.');
  }
  await checkFreePort(manifest.debugPort);
}

async function updatePlugin(options, manifest) {
  await assertStopped(manifest);
  const previousBytes = await readFile(manifest.plugin);
  if (createHash('sha256').update(previousBytes).digest('hex') !== manifest.pluginSha256) {
    throw new Error('The saved package no longer matches the sandbox manifest.');
  }
  const pluginSource = resolve(options['--plugin'] ?? await newestPlugin());
  const pluginBytes = await readFile(pluginSource);
  const pluginSha256 = createHash('sha256').update(pluginBytes).digest('hex');
  if (pluginSha256 === manifest.pluginSha256) { console.log('Sandbox already has this exact plugin package.'); return; }
  const updates = join(manifest.runDir, 'updates');
  await mkdir(updates, {recursive: true});
  if ((await lstat(updates)).isSymbolicLink() || (await realpath(updates)).toLowerCase() !== updates.toLowerCase()) {
    throw new Error('Unexpected updates directory redirection.');
  }
  const updateDir = join(updates, `${Date.now().toString(36)}-${randomUUID().slice(0, 8)}`);
  await mkdir(updateDir);
  const plugin = join(updateDir, 'plugin.zip');
  const stagedPlugins = join(updateDir, 'plugins');
  await mkdir(stagedPlugins);
  await writeFile(plugin, pluginBytes, {flag: 'wx'});
  await extractPlugin(plugin, stagedPlugins, updateDir);
  const oldPlugin = join(manifest.dirs.plugins, 'ai-bridge');
  const newPlugin = join(stagedPlugins, 'ai-bridge');
  const backupPlugin = join(updateDir, 'previous-plugin');
  // All directory moves are explicitly bounded to this verified sandbox.
  for (const path of [oldPlugin, newPlugin, backupPlugin]) {
    if (!inside(manifest.runDir, path) || path === manifest.runDir) throw new Error('Unsafe plugin replacement path.');
  }
  for (const path of [oldPlugin, newPlugin]) {
    if ((await lstat(path)).isSymbolicLink() || (await realpath(path)).toLowerCase() !== path.toLowerCase()) {
      throw new Error('Plugin directories must not redirect outside the sandbox.');
    }
  }
  const next = {...manifest, plugin, pluginSource, pluginSha256, updatedAt: new Date().toISOString(),
    previousPackages: [...(manifest.previousPackages ?? []), {
      plugin: manifest.plugin, pluginSha256: manifest.pluginSha256, extractedPlugin: backupPlugin,
    }]};
  await save(join(updateDir, 'manifest-before.json'), manifest);
  const nextManifest = join(updateDir, 'manifest-after.json');
  await save(nextManifest, next);
  await assertStopped(manifest);
  await rename(oldPlugin, backupPlugin);
  let installed = false;
  try {
    await rename(newPlugin, oldPlugin);
    installed = true;
    await rename(nextManifest, join(manifest.runDir, 'manifest.json'));
  } catch (error) {
    if (installed) await rename(oldPlugin, newPlugin);
    await rename(backupPlugin, oldPlugin);
    throw error;
  }
  console.log(json({runId: manifest.runId, pluginSha256, plugin, previousPlugin: backupPlugin,
    profilePreserved: true, manifest: join(manifest.runDir, 'manifest.json')}));
}

async function newestPlugin() {
  const directory = join(root, 'build', 'distributions');
  const candidates = await Promise.all((await readdir(directory)).filter(name => name.endsWith('.zip'))
    .map(async name => ({ path: join(directory, name), at: (await stat(join(directory, name))).mtimeMs })));
  candidates.sort((a, b) => b.at - a.at);
  if (!candidates[0]) throw new Error('No plugin ZIP; run build.sh build-plugin first.');
  return candidates[0].path;
}

const fixtureCli = `// Local metadata-only CLI. No network, hooks, credentials or provider calls.
import { createInterface } from 'node:readline';
const args = process.argv.slice(2);
if (args.includes('--version')) { console.log('2.1.0 (AI Bridge performance fixture)'); process.exit(0); }
if (args[0] === 'auth' && args[1] === 'status') {
  console.log(JSON.stringify({loggedIn:false,authMethod:'none',apiProvider:'fixture'})); process.exit(0);
}
if (!args.includes('--input-format') || !args.includes('stream-json')) {
  console.error('Unsupported local fixture CLI command.'); process.exit(2);
}
const lines = createInterface({input:process.stdin});
lines.on('line', line => {
  let request; try {request=JSON.parse(line);} catch {return;}
  if (request.type === 'control_request') {
    const initialize = request.request?.subtype === 'initialize';
    const response = initialize ? {commands:[],agents:[],models:[{value:'fixture',displayName:'Local fixture',description:'No provider'}],
      output_style:'default',available_output_styles:['default'],account:{},pid:process.pid} : {};
    console.log(JSON.stringify({type:'control_response',response:{subtype:'success',request_id:request.request_id,response}}));
  } else if (request.type === 'user') {
    console.log(JSON.stringify({type:'result',subtype:'error_during_execution',is_error:true,
      errors:['The local performance fixture does not send prompts to a provider.']}));
  }
});
`;

async function extractPlugin(archive, destination, runDir) {
  const script = join(runDir, 'extract-plugin.ps1');
  // Validate every expanded path before extracting; no cleanup/delete operations.
  await writeFile(script, `param([string]$Archive, [string]$Destination)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = [IO.Path]::GetFullPath($Destination).TrimEnd('\\') + '\\'
$zip = [IO.Compression.ZipFile]::OpenRead($Archive)
try {
  foreach ($entry in $zip.Entries) {
    $target = [IO.Path]::GetFullPath([IO.Path]::Combine($root, $entry.FullName))
    if (-not $target.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) { throw 'Unsafe ZIP entry path' }
    if ($entry.FullName.EndsWith('/') -or $entry.FullName.EndsWith('\\')) { [IO.Directory]::CreateDirectory($target) | Out-Null }
    else {
      [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($target)) | Out-Null
      [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $target, $false)
    }
  }
} finally { $zip.Dispose() }
`, 'utf8');
  const powershell = join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
  await exec(powershell, ['-NoLogo', '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', script,
    '-Archive', archive, '-Destination', destination], { windowsHide: true, timeout: 60_000, maxBuffer: 1024 * 1024 });
  if (!(await readdir(join(destination, 'ai-bridge', 'lib'))).some(name => /^ai-bridge-.*\.jar$/.test(name))) {
    throw new Error('Prepared ZIP does not contain the AI Bridge plugin.');
  }
}

async function prepare(options, runDir) {
  const ide = resolve(options['--ide'] ?? 'C:/Program Files/JetBrains/IntelliJ IDEA 2026.2.2');
  const info = JSON.parse(await readFile(join(ide, 'product-info.json'), 'utf8'));
  const launch = info.launch.find(item => item.os === 'Windows' && item.arch === 'amd64');
  if (!launch) throw new Error('An amd64 Windows IDE installation is required.');
  const executable = resolve(ide, launch.launcherPath);
  const originalVmOptions = resolve(ide, launch.vmOptionsFilePath);
  if (!inside(ide, executable) || !inside(ide, originalVmOptions)) throw new Error('Unexpected IDE installation paths.');
  await stat(executable);
  const vmOptions = await readFile(originalVmOptions, 'utf8');
  const pluginSource = resolve(options['--plugin'] ?? await newestPlugin());
  const pluginBytes = await readFile(pluginSource);
  const debugPort = Number(options['--debug-port'] ?? 9231);
  if (!Number.isInteger(debugPort) || debugPort < 1024 || debugPort > 65535) throw new Error('Debug port must be 1024..65535.');
  await mkdir(runsRoot, { recursive: true });
  await mkdir(runDir); // EEXIST is intentional: never overwrite a previous run.
  const dirs = Object.fromEntries(['config', 'system', 'plugins', 'log', 'project', 'home', 'temp', 'fixture']
    .map(name => [name, join(runDir, name)]));
  for (const directory of Object.values(dirs)) await mkdir(directory);
  for (const directory of [join(dirs.home, 'AppData', 'Roaming'), join(dirs.home, 'AppData', 'Local'),
    join(dirs.home, '.claude'), join(dirs.home, '.ai-bridge'), join(dirs.project, '.idea')]) await mkdir(directory, { recursive: true });
  const plugin = join(runDir, 'plugin.zip');
  await writeFile(plugin, pluginBytes);
  await extractPlugin(plugin, dirs.plugins, runDir);
  const properties = join(runDir, 'idea.properties');
  const vmFile = join(runDir, 'idea.vmoptions');
  await writeFile(properties, ['config', 'system', 'plugins', 'log'].map(name => `idea.${name}.path=${slash(dirs[name])}`).join('\n') + '\n', 'utf8');
  await writeFile(vmFile, vmOptions.trimEnd() + '\n' + [
    `-Duser.home=${slash(dirs.home)}`, `-Djava.io.tmpdir=${slash(dirs.temp)}`,
    '-Daibridge.dev.mode=false', '-Daibridge.performance.diagnostics=true', '-Didea.auto.reload.plugins=false',
    `-Dide.browser.jcef.debug.port=${debugPort}`, '-Dide.browser.jcef.debug.port.random.enabled=false',
  ].join('\n') + '\n', 'utf8');
  await writeFile(join(dirs.project, 'fixture.txt'), 'AI Bridge isolated performance fixture. No user project files.\n', 'utf8');
  await writeFile(join(dirs.fixture, 'claude.mjs'), fixtureCli, 'utf8');
  const cliPath = join(dirs.fixture, 'claude.cmd');
  if (/[\r\n%]/.test(process.execPath)) throw new Error('Unsupported Node executable path for fixture command.');
  await writeFile(cliPath, `@echo off\r\n"${process.execPath}" "%~dp0claude.mjs" %*\r\n`, 'utf8');
  await writeFile(join(dirs.home, '.ai-bridge', 'settings.js'), 'export default ' + json({
    cliPath: slash(cliPath), nodePath: slash(process.execPath), uiLanguage: 'english', theme: 'dark',
    hostMode: 'editor-tab', lowResourceMode: true, chatPagination: true,
    env: { CLAUDE_CONFIG_DIR: slash(join(dirs.home, '.claude')) },
  }), 'utf8');
  await save(join(dirs.home, '.claude', 'settings.json'), {});
  const manifest = { schema: 1, runId: options.id, preparedAt: new Date().toISOString(), runDir, dirs,
    ide, executable, ideVersion: info.version, ideBuild: info.buildNumber, productCode: info.productCode,
    plugin, pluginSource, pluginSha256: createHash('sha256').update(pluginBytes).digest('hex'),
    properties, vmFile, debugPort, nodeExecutable: process.execPath, fixtureCli: cliPath,
    fixture: 'Packaged plugin and real Windows IDE/JCEF/backend; isolated home/project and local metadata-only CLI; no provider workload.' };
  await save(join(runDir, 'manifest.json'), manifest);
  console.log(json(manifest));
}

function isolatedEnvironment(manifest) {
  const allowed = new Set(['PATH', 'PATHEXT', 'SYSTEMROOT', 'WINDIR', 'SYSTEMDRIVE', 'COMSPEC',
    'PROGRAMFILES', 'PROGRAMFILES(X86)', 'PROGRAMW6432', 'COMMONPROGRAMFILES', 'COMMONPROGRAMFILES(X86)',
    'PROGRAMDATA', 'ALLUSERSPROFILE', 'NUMBER_OF_PROCESSORS', 'PROCESSOR_ARCHITECTURE', 'PROCESSOR_IDENTIFIER']);
  const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => allowed.has(key.toUpperCase())));
  const { dirs } = manifest;
  return { ...env, HOME: dirs.home, USERPROFILE: dirs.home,
    HOMEDRIVE: dirs.home.slice(0, 2), HOMEPATH: dirs.home.slice(2),
    APPDATA: join(dirs.home, 'AppData', 'Roaming'), LOCALAPPDATA: join(dirs.home, 'AppData', 'Local'),
    TEMP: dirs.temp, TMP: dirs.temp, IDEA_PROPERTIES: manifest.properties, IDEA_VM_OPTIONS: manifest.vmFile,
    IDEA_JDK: join(manifest.ide, 'jbr'), AI_BRIDGE_DEV_MODE: 'false',
    AI_BRIDGE_NODE_PATH_OVERRIDE: manifest.nodeExecutable, CLAUDE_CONFIG_DIR: join(dirs.home, '.claude') };
}

async function checkFreePort(port) {
  const probe = createServer();
  await new Promise((yes, no) => { probe.once('error', no); probe.listen(port, '127.0.0.1', yes); });
  await new Promise(resolveClosed => probe.close(resolveClosed));
}

async function launch(manifest) {
  const statePath = join(manifest.runDir, 'process.json');
  let recorded;
  try { recorded = JSON.parse(await readFile(statePath, 'utf8')); } catch (error) { if (error.code !== 'ENOENT') throw error; }
  if (recorded?.status === 'running') throw new Error('This profile has an owned run recorded as active. Stop it through its broker or prepare a new run ID.');
  await checkFreePort(manifest.debugPort);
  const control = `\\\\.\\pipe\\ai-bridge-ide-perf-${randomUUID()}`;
  const broker = createServer(socket => {
    let input = '';
    socket.setEncoding('utf8');
    socket.setTimeout(1000, () => socket.destroy());
    socket.on('error', () => {});
    socket.on('data', data => {
      input += data;
      if (input.length > 1024) { socket.destroy(); return; }
      if (input.trim() === 'stop') { socket.end('stopping\n'); stop(); }
    });
  });
  await new Promise((yes, no) => { broker.once('error', no); broker.listen(control, yes); });
  const stdout = createWriteStream(join(manifest.dirs.log, 'launcher.stdout.log'), { flags: 'a' });
  const stderr = createWriteStream(join(manifest.dirs.log, 'launcher.stderr.log'), { flags: 'a' });
  // This is the interactive test IDE. Hiding its native launcher can also hide
  // the first-run modal, leaving startup blocked with no targetable window.
  const child = spawn(manifest.executable, [manifest.dirs.project], {
    cwd: manifest.dirs.project, env: isolatedEnvironment(manifest), windowsHide: false,
    detached: false, stdio: ['ignore', 'pipe', 'pipe'],
  });
  child.stdout.pipe(stdout); child.stderr.pipe(stderr);
  // Observe exit immediately: a launcher can finish before the metadata write.
  const closed = new Promise(yes => child.once('close', (code, signal) => yes({ code, signal })));
  let stopping = false;
  function stop() {
    if (stopping || child.exitCode !== null || child.signalCode !== null) return;
    stopping = true;
    child.kill(); // Retained ChildProcess handle, never a PID loaded from JSON.
  }
  process.on('SIGINT', stop); process.on('SIGTERM', stop); process.on('exit', stop);
  let state;
  try {
    await new Promise((yes, no) => { child.once('spawn', yes); child.once('error', no); });
    state = { runId: manifest.runId, brokerPid: process.pid, idePid: child.pid, controlPipe: control,
      startedAt: new Date().toISOString(), status: 'running', debugPort: manifest.debugPort,
      pluginSha256: manifest.pluginSha256,
      ideaLog: join(manifest.dirs.log, 'idea.log'), project: manifest.dirs.project };
    await save(statePath, state);
    console.log(json(state));
    const outcome = await closed;
    await save(statePath, { ...state, status: 'exited', exitedAt: new Date().toISOString(), ...outcome });
  } finally {
    stop();
    process.off('SIGINT', stop); process.off('SIGTERM', stop); process.off('exit', stop);
    stdout.end(); stderr.end();
    await new Promise(resolveClosed => broker.close(resolveClosed));
  }
}

async function stopBroker(runDir) {
  const state = JSON.parse(await readFile(join(runDir, 'process.json'), 'utf8'));
  if (state.status !== 'running') { console.log('Recorded IDE run has already exited.'); return; }
  if (!/^\\\\\.\\pipe\\ai-bridge-ide-perf-[a-f0-9-]+$/.test(state.controlPipe ?? '')) throw new Error('Invalid broker control pipe.');
  await new Promise((yes, no) => {
    const socket = createConnection(state.controlPipe);
    socket.setTimeout(3000, () => { socket.destroy(); no(new Error('Live broker did not answer; no PID was killed.')); });
    socket.once('error', no);
    socket.once('connect', () => socket.write('stop\n'));
    socket.once('data', () => { socket.end(); yes(); });
  });
  console.log('Stop requested from the owning broker; no stored PID was used.');
}

async function main() {
  const options = parseArgs(process.argv.slice(2));
  if (options.help) { console.log(help); return; }
  if (process.platform !== 'win32') throw new Error('Use Windows Node through the Git Bash build runner.');
  const runDir = resolve(runsRoot, options.id);
  if (!inside(runsRoot, runDir) || runDir === runsRoot) throw new Error('Invalid sandbox path.');
  if (options.mode === 'prepare') return prepare(options, runDir);
  if (options.mode === 'stop') return stopBroker(runDir);
  const manifest = JSON.parse(await readFile(join(runDir, 'manifest.json'), 'utf8'));
  await assertOwnedSandbox(manifest, runDir, options.id);
  if (options.mode === 'status') {
    let state = null;
    try { state = JSON.parse(await readFile(join(runDir, 'process.json'), 'utf8')); } catch {}
    console.log(json({ manifest, state })); return;
  }
  return withProfileLock(runDir, () => options.mode === 'update-plugin'
    ? updatePlugin(options, manifest) : launch(manifest));
}

main().catch(error => { console.error(error.message); process.exitCode = 1; });
