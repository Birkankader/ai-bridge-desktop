/** Read-only Windows IDE process-tree measurement. No timers or process termination. */
import {execFile} from 'node:child_process';
import {existsSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {basename} from 'node:path';
import {promisify} from 'node:util';

const exec = promisify(execFile);
const GROUPS = ['ide', 'jcef', 'backend', 'cli', 'fsnotifier', 'other'];
const validPid = value => Number.isInteger(value) && value > 0 && value <= 0xffff_ffff;
const validCounter = value => value === null || (typeof value === 'number' && Number.isFinite(value) && value >= 0);
const identity = value => typeof value === 'string' && /^\d{1,20}$/.test(value);
const moduleHelper = fileURLToPath(new URL('../backend/dist/ai-bridge-job.exe', import.meta.url));

function samplingEnvironment() {
  // An older helper can interpret an unknown switch as a launch session ID.
  return Object.fromEntries(Object.entries(process.env).filter(([key]) => key.toUpperCase() !== 'AI_BRIDGE_JOB_CMDLINE'));
}

async function nativeSnapshot(rootPid, helperPath) {
  const {stdout} = await exec(helperPath, ['--resources', String(rootPid)], {
    windowsHide: true, timeout: 1500, maxBuffer: 1024 * 1024, encoding: 'utf8', env: samplingEnvironment(),
  });
  const rows = JSON.parse(stdout.replace(/^\uFEFF/, '').trim());
  if (!Array.isArray(rows) || rows.some(row => !row || !validPid(row.pid)
    || !Number.isInteger(row.ppid) || row.ppid < 0 || row.ppid > 0xffff_ffff
    || !validCounter(row.rssBytes) || (row.rssBytes !== null && !Number.isSafeInteger(row.rssBytes))
    || !validCounter(row.cpuSeconds) || !(row.identity === null || identity(row.identity)))) {
    throw new Error('Invalid native IDE resource snapshot.');
  }
  return rows;
}

async function processMetadata(rootPid) {
  // No command-line property is requested or emitted. Metadata is read explicitly
  // at setup/phase boundaries, never by an invisible periodic background poller.
  const script = `
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
$entries=@(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,Name,ExecutablePath)
$wanted=[System.Collections.Generic.HashSet[uint32]]::new()
[void]$wanted.Add(${rootPid})
do {
  $before=$wanted.Count
  foreach($entry in $entries) { if($wanted.Contains([uint32]$entry.ParentProcessId)) { [void]$wanted.Add([uint32]$entry.ProcessId) } }
} while($wanted.Count -ne $before)
$result=@(foreach($entry in $entries) {
  if(-not $wanted.Contains([uint32]$entry.ProcessId)) { continue }
  $created=$null
  try { $created=(Get-Process -Id $entry.ProcessId -ErrorAction Stop).StartTime.ToUniversalTime().ToFileTimeUtc().ToString() } catch {}
  [pscustomobject]@{pid=[uint32]$entry.ProcessId; ppid=[uint32]$entry.ParentProcessId; name=$entry.Name; path=$entry.ExecutablePath; identity=$created}
})
ConvertTo-Json -InputObject $result -Depth 3 -Compress
`;
  const {stdout} = await exec('powershell.exe', ['-NoProfile', '-NonInteractive', '-EncodedCommand', Buffer.from(script, 'utf16le').toString('base64')], {
    windowsHide: true, timeout: 15_000, maxBuffer: 1024 * 1024, encoding: 'utf8',
  });
  const rows = JSON.parse(stdout.replace(/^\uFEFF/, '').trim());
  if (!Array.isArray(rows)) throw new Error('Invalid IDE process metadata snapshot.');
  return rows;
}

/** Bind the loopback CDP endpoint to this IDE before navigating any page. */
export async function verifyJcefDebugPort({rootPid, port, helperPath = moduleHelper} = {}) {
  if (process.platform !== 'win32') throw new Error('JCEF port verification requires Windows Node.');
  if (!validPid(rootPid) || !Number.isInteger(port) || port < 1024 || port > 65535) throw new Error('Invalid IDE PID or JCEF debug port.');
  if (!existsSync(helperPath)) throw new Error('Build the bundled native helper before JCEF port verification.');
  const before = selectIdeTree(rootPid, await nativeSnapshot(rootPid, helperPath));
  const created = before.find(row => row.pid === rootPid)?.identity;
  if (!identity(created)) throw new Error('The requested IDE identity is unavailable.');
  const script = `$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue';
$owners=@(Get-NetTCPConnection -LocalPort ${port} -State Listen -ErrorAction Stop | Where-Object { $_.LocalAddress -eq '127.0.0.1' -or $_.LocalAddress -eq '0.0.0.0' } | Select-Object -ExpandProperty OwningProcess -Unique);
ConvertTo-Json -InputObject $owners -Compress`;
  const {stdout} = await exec('powershell.exe', ['-NoProfile', '-NonInteractive', '-EncodedCommand', Buffer.from(script, 'utf16le').toString('base64')], {
    windowsHide: true, timeout: 15_000, maxBuffer: 64 * 1024, encoding: 'utf8',
  });
  const owners = JSON.parse(stdout.replace(/^\uFEFF/, '').trim());
  const after = selectIdeTree(rootPid, await nativeSnapshot(rootPid, helperPath));
  return verifyPortOwnership(rootPid, created, owners, before, after, port);
}

/** Pure identity check shared by the native port verifier and focused tests. */
export function verifyPortOwnership(rootPid, rootIdentity, ownerPids, before, after, port) {
  if (!identity(rootIdentity) || before.find(row => row.pid === rootPid)?.identity !== rootIdentity
    || after.find(row => row.pid === rootPid)?.identity !== rootIdentity
    || !Array.isArray(ownerPids) || !ownerPids.length || ownerPids.some(pid => !validPid(pid))) {
    throw new Error('JCEF debug port ownership could not be bound to the requested IDE.');
  }
  const first = new Map(selectIdeTree(rootPid, before).map(row => [row.pid, row]));
  const last = new Map(selectIdeTree(rootPid, after).map(row => [row.pid, row]));
  for (const pid of ownerPids) {
    if (!identity(first.get(pid)?.identity) || first.get(pid)?.identity !== last.get(pid)?.identity) {
      throw new Error('JCEF debug port belongs to a different or changed process tree.');
    }
  }
  return {verified: true, rootPid, rootIdentity, port, ownerPids: [...new Set(ownerPids)]};
}

/** Drop stale parent-PID links: a child cannot predate the parent's creation. */
export function selectIdeTree(rootPid, rows) {
  const byPid = new Map(rows.map(row => [row.pid, row]));
  const children = new Map();
  for (const row of rows) {
    const parent = byPid.get(row.ppid);
    if (identity(row.identity) && identity(parent?.identity) && BigInt(row.identity) < BigInt(parent.identity)) continue;
    const list = children.get(row.ppid) ?? [];
    list.push(row.pid);
    children.set(row.ppid, list);
  }
  const pending = [rootPid], seen = new Set(), selected = [];
  while (pending.length) {
    const pid = pending.pop();
    if (seen.has(pid)) continue;
    seen.add(pid);
    const row = byPid.get(pid);
    if (!row) continue;
    selected.push(row);
    pending.push(...(children.get(pid) ?? []));
  }
  return selected;
}

function metricSummary(values) {
  const measured = values.filter(value => value !== null && Number.isFinite(value));
  if (!measured.length) return {measured: 0, missing: values.length, min: null, max: null, mean: null, p50: null, p95: null};
  const sorted = [...measured].sort((a, b) => a - b);
  return {measured: measured.length, missing: values.length - measured.length, min: sorted[0], max: sorted.at(-1),
    mean: measured.reduce((sum, value) => sum + value, 0) / measured.length,
    p50: sorted[Math.ceil(sorted.length * .5) - 1], p95: sorted[Math.ceil(sorted.length * .95) - 1]};
}

export function summarizeResourceSamples(samples) {
  // Also normalize older raw captures: if a process disappears, its final CPU
  // counter cannot be recovered. Exclude that interval rather than presenting
  // the remaining processes as a complete aggregate. Never mutate raw records.
  let preceding;
  samples = samples.map(row => {
    const current = new Map(row.processes?.map(process => [process.pid, process.identity]) ?? []);
    const exited = row.intervalMs > 0 && preceding?.phase === row.phase
      ? (preceding.processes ?? []).filter(process => current.get(process.pid) !== process.identity) : [];
    preceding = row;
    if (!exited.length) return row;
    const affected = new Set(['total', ...exited.map(process => process.group)]);
    return {...row, groups: Object.fromEntries(Object.entries(row.groups).map(([group, value]) => [group,
      affected.has(group) ? {...value, cpuPercentOneCore: null, cpuDeltaSeconds: null} : value]))};
  });
  const cpuCoverage = (rows, group) => {
    let measuredIntervalMs = 0, missingIntervalMs = 0, cpuDeltaSeconds = 0;
    for (const row of rows) {
      if (!(row.intervalMs > 0)) continue; // The phase's baseline has no CPU interval.
      const delta = row.groups[group].cpuDeltaSeconds;
      if (delta === null || !Number.isFinite(delta)) missingIntervalMs += row.intervalMs;
      else { measuredIntervalMs += row.intervalMs; cpuDeltaSeconds += delta; }
    }
    return {timeWeightedMean: measuredIntervalMs > 0 ? cpuDeltaSeconds * 100_000 / measuredIntervalMs : null,
      measuredIntervalMs, missingIntervalMs, cpuDeltaSeconds: measuredIntervalMs > 0 ? cpuDeltaSeconds : null};
  };
  const summarize = rows => ({samples: rows.length,
    samplingElapsedMs: metricSummary(rows.map(row => row.samplingElapsedMs)),
    groups: Object.fromEntries(['total', ...GROUPS].map(group => [group, {
      workingSetSumBytes: metricSummary(rows.map(row => row.groups[group].workingSetSumBytes)),
      cpuPercentOneCore: {...metricSummary(rows.map(row => row.groups[group].cpuPercentOneCore)), ...cpuCoverage(rows, group)},
      processCount: metricSummary(rows.map(row => row.groups[group].processCount)),
    }])),
  });
  return {quantileMethod: 'nearest-rank', cpuCoveragePolicy: 'exclude-observed-birth-exit-or-pid-reuse-intervals',
    all: summarize(samples), phases: Object.fromEntries([...new Set(samples.map(row => row.phase))]
    .map(phase => [phase, summarize(samples.filter(row => row.phase === phase))]))};
}

/**
 * Initialize before a measured phase; collect() is one explicit native read.
 * backendPid/cliPids can be bound to the plugin's RPC-reported PIDs. Otherwise
 * only a single direct child named node.exe is inferred as the backend.
 */
export async function createJcefResourceSampler({rootPid, helperPath = moduleHelper, backendPid, cliPids = []} = {}) {
  if (process.platform !== 'win32') throw new Error('The IDE sampler requires Windows Node.');
  if (!validPid(rootPid) || (backendPid !== undefined && !validPid(backendPid)) || cliPids.some(pid => !validPid(pid))) {
    throw new Error('Invalid IDE/backend/CLI process identity.');
  }
  if (!existsSync(helperPath)) throw new Error('Build the bundled native helper before IDE resource measurement.');
  let metadata = new Map();
  let rootIdentity;
  let previous = new Map();
  let previousGroups = new Map();
  let previousAt;
  let previousPhase;
  let pending;
  let pendingPhase;
  const samples = [];
  const refreshMetadata = async () => {
    const rows = selectIdeTree(rootPid, await processMetadata(rootPid));
    if (rootIdentity && rows.find(row => row.pid === rootPid)?.identity !== rootIdentity) {
      throw new Error('The measured IDE exited or its PID was reused during metadata refresh.');
    }
    metadata = new Map(rows.map(row => [row.pid, row]));
    return rows;
  };
  await refreshMetadata();
  const initial = selectIdeTree(rootPid, await nativeSnapshot(rootPid, helperPath));
  rootIdentity = initial.find(row => row.pid === rootPid)?.identity;
  if (!identity(rootIdentity)) throw new Error('The requested IDE is absent or its creation identity is unavailable.');
  const boundPids = new Map();
  for (const pid of [...(backendPid === undefined ? [] : [backendPid]), ...cliPids]) {
    const created = initial.find(row => row.pid === pid)?.identity;
    if (!identity(created)) throw new Error('An explicitly bound backend/CLI PID is not in the measured IDE tree.');
    boundPids.set(pid, created);
  }

  const collect = ({phase = 'unspecified'} = {}) => {
    if (pending) return pendingPhase === phase ? pending : pending.then(() => collect({phase}));
    pendingPhase = phase;
    pending = (async () => {
      const started = performance.now();
      const rows = selectIdeTree(rootPid, await nativeSnapshot(rootPid, helperPath));
      const ended = performance.now();
      const at = (started + ended) / 2;
      if (rows.find(row => row.pid === rootPid)?.identity !== rootIdentity) {
        throw new Error('The measured IDE exited or its PID was reused; refusing to measure another process.');
      }
      // A phase's first sample establishes its own CPU baseline; do not attribute
      // the preceding startup/idle interval to a later streaming phase.
      const elapsedMs = previousAt === undefined || previousPhase !== phase ? null : at - previousAt;
      const byPid = new Map(rows.map(row => [row.pid, row]));
      const known = row => {
        const entry = metadata.get(row.pid);
        return entry?.identity === row.identity ? entry : undefined;
      };
      const names = new Map(rows.map(row => [row.pid, known(row)?.name?.toLowerCase()]));
      const directNodes = rows.filter(row => row.ppid === rootPid && /^(node|nodejs)\.exe$/.test(names.get(row.pid) ?? ''));
      const backendRoot = backendPid === undefined ? (directNodes.length === 1 ? directNodes[0].pid : undefined)
        : (byPid.get(backendPid)?.identity === boundPids.get(backendPid) ? backendPid : undefined);
      const hasAncestor = (row, matches) => {
        const seen = new Set();
        for (let current = row; current && !seen.has(current.pid); current = byPid.get(current.ppid)) {
          seen.add(current.pid);
          if (matches(current)) return true;
        }
        return false;
      };
      const processes = rows.map(row => {
        let group = 'other';
        if (row.pid === rootPid) group = 'ide';
        else if (hasAncestor(row, entry => /^(cef_server|jcef_helper)\.exe$/.test(names.get(entry.pid) ?? ''))) group = 'jcef';
        else if (row.pid === backendRoot) group = 'backend';
        else if (hasAncestor(row, entry => (cliPids.includes(entry.pid) && entry.identity === boundPids.get(entry.pid))
          || (hasAncestor(entry, ancestor => ancestor.pid === backendRoot)
            && /^(claude|codex|ai-bridge-job)\.exe$/.test(names.get(entry.pid) ?? '')))) group = 'cli';
        else if (hasAncestor(row, entry => names.get(entry.pid) === 'fsnotifier.exe')) group = 'fsnotifier';
        const prior = previous.get(row.pid);
        const cpuDelta = elapsedMs > 0 && row.cpuSeconds !== null && prior?.identity === row.identity
          && prior.cpuSeconds !== null && row.cpuSeconds >= prior.cpuSeconds ? row.cpuSeconds - prior.cpuSeconds : null;
        const info = known(row);
        return {...row, name: info?.name ?? null, executablePath: info?.path ?? null, group,
          metadataKnown: !!info, cpuDeltaSeconds: cpuDelta,
          cpuPercentOneCore: cpuDelta === null ? null : cpuDelta * 100_000 / elapsedMs};
      });
      const exitedOrReplacedProcesses = elapsedMs > 0
        ? [...previous.values()].filter(row => byPid.get(row.pid)?.identity !== row.identity)
          .map(row => ({pid: row.pid, identity: row.identity, group: previousGroups.get(row.pid) ?? 'other'})) : [];
      const aggregate = (members, group) => ({processCount: members.length,
        workingSetSumBytes: members.every(row => row.rssBytes !== null) ? members.reduce((sum, row) => sum + row.rssBytes, 0) : null,
        cpuPercentOneCore: !exitedOrReplacedProcesses.some(row => group === 'total' || row.group === group)
          && members.every(row => row.cpuPercentOneCore !== null) ? members.reduce((sum, row) => sum + row.cpuPercentOneCore, 0) : null,
        cpuDeltaSeconds: !exitedOrReplacedProcesses.some(row => group === 'total' || row.group === group)
          && members.every(row => row.cpuDeltaSeconds !== null) ? members.reduce((sum, row) => sum + row.cpuDeltaSeconds, 0) : null,
      });
      const sample = {timestamp: new Date().toISOString(), phase, rootPid, rootIdentity, intervalMs: elapsedMs,
        samplingElapsedMs: ended - started,
        labels: {memory: 'Sum of process working sets; shared pages may be counted more than once. Not unique physical RAM.',
          cpu: '100% = one fully occupied logical CPU; can exceed 100%. Observed process exits invalidate the affected CPU interval; processes born and exited entirely between samples are unobserved.',
          scope: 'Pinned IDE process and current descendants, including JVM/JCEF/backend/CLI when present. Sampler is outside this tree.'},
        inferredBackendPid: backendRoot ?? null,
        exitedOrReplacedProcesses,
        unknownMetadataPids: processes.filter(row => !row.metadataKnown).map(row => row.pid),
        groups: {total: aggregate(processes, 'total'), ...Object.fromEntries(GROUPS.map(group => [group, aggregate(processes.filter(row => row.group === group), group)]))},
        processes};
      previous = new Map(rows.map(row => [row.pid, row]));
      previousGroups = new Map(processes.map(row => [row.pid, row.group]));
      previousAt = at;
      previousPhase = phase;
      samples.push(sample);
      return sample;
    })().finally(() => { pending = undefined; });
    return pending;
  };
  return {collect, refreshMetadata, summary: () => summarizeResourceSamples(samples),
    scope: {rootPid, rootIdentity, helperPath: basename(helperPath), groups: GROUPS}};
}
