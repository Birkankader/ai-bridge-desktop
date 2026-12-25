import { useEffect, useRef, useState } from 'react';
import { SettingSection } from './common';
import { SettingEntryView } from './common/SettingEntryView';
import { AllProjectsNote } from './common/AllProjectsNote';
import { RelatedSettings } from './common/RelatedSettings';
import { SettingFold } from './common/SettingFold';
import { rememberAdvancedOpen, useAdvancedOpen } from './common/advancedFoldStore';
import { useSettings } from '@/contexts/SettingsContext';
import { SharedProfile } from './Model/SharedProfile';
import { useScopeKey } from './common/useScopeKey';
import { useTranslation } from '@/i18n';
import { AgentTabs } from './AgentTabs';
import { availableEntries, labelOf, type SettingEntry, type SettingsCategory } from './catalog';
import { useSettingsSearch } from './SettingsSearch';
import { holdInView } from './holdInView';
import { useIsPerProject } from './perProject';
import { SettingKey } from '@/types/settings';

type Block =
  | { kind: 'rows'; group?: string; description?: string; entries: SettingEntry[] }
  | { kind: 'panel'; entry: SettingEntry };

/** Consecutive rows of the same group share one box; a panel brings its own. */
function blocksOf(entries: SettingEntry[]): Block[] {
  const blocks: Block[] = [];
  for (const entry of entries) {
    const last = blocks[blocks.length - 1];
    if (entry.kind === 'panel') blocks.push({ kind: 'panel', entry });
    else if (last?.kind === 'rows' && last.group === entry.group) last.entries.push(entry);
    else blocks.push({ kind: 'rows', group: entry.group, description: entry.groupDescription, entries: [entry] });
  }
  return blocks;
}

/**
 * The targets their page has already brought into view: a page that is drawn again (another scope,
 * another agent) must not take the keyboard back to where its reader once came in.
 */
const arrived = new WeakSet<object>();

/**
 * A run of entries in their boxes, then the rows marked `advanced` in one folded box under them.
 * `foldId` names that box for what the user left open (`category`, or `category:agent`).
 *
 * Rows are keyed by scope and project: an in-flight save stays with the scope where the edit was
 * made, and its draft never shows up under another one. `waiting` are the panels of all projects
 * while "This project" is on: they stay, unseen, because one may hold a form that is half filled in.
 */
function EntryBlocks({ entries, waiting = [], foldId }: { entries: SettingEntry[]; waiting?: SettingEntry[]; foldId: string }) {
  const { t } = useTranslation('settings');
  const { target } = useSettingsSearch();
  const scopeKey = useScopeKey();
  const ref = useRef<HTMLDivElement>(null);
  const shown = entries.map((entry) => entry.id).join(' ');
  const plain = entries.filter((entry) => !entry.advanced);
  const advanced = entries.filter((entry) => entry.advanced);

  // The user's own choice is remembered; a search result opens the box for this visit only.
  const remembered = useAdvancedOpen(foldId);
  const [jumped, setJumped] = useState(false);
  const open = remembered || jumped;
  const jump = advanced.some((entry) => entry.id === target?.id);
  useEffect(() => { if (jump) setJumped(true); }, [target, jump]);
  const toggle = () => {
    setJumped(false);
    rememberAdvancedOpen(foldId, !open);
  };

  // Arriving from a search result: bring the setting into view and onto its control, once per
  // visit, so opening the box later does not pull the page back to it.
  useEffect(() => {
    if (!target || arrived.has(target)) return;
    const frame = ref.current?.querySelector<HTMLElement>(`[data-setting-id="${target.id}"]:not([hidden])`);
    if (!frame) return;
    arrived.add(target);
    holdInView(frame, { panel: frame.dataset.settingKind === 'panel' });
  }, [target, shown, open]);

  const frame = (entry: SettingEntry, hidden = false) => (
    <div
      key={entry.scoped ? `${scopeKey}:${entry.id}` : entry.id}
      hidden={hidden}
      data-setting-id={entry.id}
      data-setting-key={entry.settingKey}
      data-setting-kind={entry.kind}
      tabIndex={-1}
      className={`workbench-setting-entry${target?.id === entry.id ? ' workbench-setting-match' : ''}`}
    >
      <SettingEntryView entry={entry} />
    </div>
  );

  // A box whose heading names what it edits draws its own title; the rest use their i18n key.
  const groupTitle = (block: Extract<Block, { kind: 'rows' }>) => {
    const Named = block.entries.find(entry => entry.groupTitle)?.groupTitle;
    if (Named) return <Named />;
    return block.group ? t(block.group) : undefined;
  };

  return (
    <div ref={ref}>
      {/* One list, so a panel keeps what is in it as it moves between the shown and the waiting. */}
      {[
        ...blocksOf(plain).map((block) =>
          block.kind === 'panel' ? frame(block.entry) : (
            <SettingSection key={`${scopeKey}:${block.entries[0].id}`} title={groupTitle(block)} description={block.description && t(block.description)}>
              {block.entries.map((entry) => frame(entry))}
            </SettingSection>
          )),
        ...waiting.map((entry) => frame(entry, true)),
      ]}
      {advanced.length > 0 && (
        <SettingFold names={advanced.map((entry) => labelOf(entry, t))} open={open} onToggle={toggle}>
          <SettingSection key={scopeKey}>{advanced.map((entry) => frame(entry))}</SettingSection>
        </SettingFold>
      )}
    </div>
  );
}

/**
 * One settings category, rendered from the catalog. Entries that belong to one agent
 * sit behind the agent switch; the rest are always on the page, above it.
 *
 * "This project" shows only what a project can have a value of its own for, and one line that
 * says where the rest is: a greyed copy of it would only be in the way of what can be changed.
 */
export function CategoryPage({ category }: { category: SettingsCategory }) {
  const scopeKey = useScopeKey();
  const { scope, settings, scopeSettings } = useSettings();
  const { target } = useSettingsSearch();
  const isPerProject = useIsPerProject();
  const inScope = (list: SettingEntry[]) => (scope === 'project' ? list.filter(isPerProject) : list);
  // What the switch a row waits for says on this page: a project's own copy of it is not that.
  const isOn = (key: SettingKey) => Boolean(scope === 'project' ? settings[key] : scopeSettings[key] ?? settings[key]);
  const entries = availableEntries(category.id).filter((entry) => (
    !entry.shownWhile || isOn(entry.shownWhile) || target?.id === entry.id
  ));
  const agentEntries = entries.filter((entry) => entry.agent);
  const common = entries.filter((entry) => !entry.agent);
  const shownCommon = inScope(common);
  const waiting = common.filter((entry) => entry.kind === 'panel' && !shownCommon.includes(entry));

  return (
    <>
      <EntryBlocks entries={shownCommon} waiting={waiting} foldId={category.id} />
      {shownCommon.length < common.length && <AllProjectsNote rest={shownCommon.length > 0} />}
      {agentEntries.length > 0 && (
        <AgentTabs entries={agentEntries}>
          {(shown, agent) => {
            const kept = inScope(shown);
            return (
              <div key={`${scopeKey}:${agent}`}>
                {agent === 'native' && scope === 'project' ? <SharedProfile /> : (
                  <>
                    <EntryBlocks entries={kept} foldId={`${category.id}:${agent}`} />
                    {kept.length < shown.length && <AllProjectsNote rest={kept.length > 0} />}
                  </>
                )}
              </div>
            );
          }}
        </AgentTabs>
      )}
      <RelatedSettings category={category} />
    </>
  );
}
