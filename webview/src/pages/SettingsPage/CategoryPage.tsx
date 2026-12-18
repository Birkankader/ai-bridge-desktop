import { useEffect, useRef, useState } from 'react';
import { SettingSection } from './common';
import { SettingFold } from './common/SettingFold';
import { rememberAdvancedOpen, useAdvancedOpen } from './common/advancedFoldStore';
import { useSettings } from '@/contexts/SettingsContext';
import { SharedProfile } from './Model/SharedProfile';
import { useScopeKey } from './common/useScopeKey';
import { useTranslation } from '@/i18n';
import { AgentTabs } from './AgentTabs';
import { availableEntries, type SettingEntry, type SettingsCategory } from './catalog';
import { useSettingsSearch } from './SettingsSearch';
import { StreamSafeErrorBoundary } from '@/components/StreamSafeErrorBoundary';
import { ErrorNotice } from '@/components/ErrorNotice';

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

const CONTROL = 'input:not([disabled]),select:not([disabled]),textarea:not([disabled]),button:not([disabled])';

/**
 * A run of entries in their boxes, then the rows marked `advanced` in one folded box under them.
 * `foldId` names that box for what the user left open (`category`, or `category:agent`).
 */
function EntryBlocks({ entries, foldId }: { entries: SettingEntry[]; foldId: string }) {
  const { t } = useTranslation('settings');
  const { target } = useSettingsSearch();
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
  const arrived = useRef<{ id: string } | null>(null);
  useEffect(() => {
    if (!target || arrived.current === target) return;
    const frame = ref.current?.querySelector<HTMLElement>(`[data-setting-id="${target.id}"]`);
    if (!frame) return;
    arrived.current = target;
    frame.scrollIntoView?.({ block: 'center' });
    (frame.querySelector<HTMLElement>(CONTROL) ?? frame).focus({ preventScroll: true });
  }, [target, shown, open]);

  const frame = (entry: SettingEntry) => {
    const Component = entry.component;
    return (
      <div
        key={entry.id}
        data-setting-id={entry.id}
        data-setting-key={entry.settingKey}
        tabIndex={-1}
        className={`workbench-setting-entry${target?.id === entry.id ? ' workbench-setting-match' : ''}`}
      >
        {/* One setting that fails to draw is shown as failed in its own place;
            the rest of the page goes on working. */}
        <StreamSafeErrorBoundary renderKey={entry.id} fallback={(retry, error) => (
          <ErrorNotice
            variant="inline"
            title={t('entryError.title')}
            explanation={t('entryError.explanation')}
            error={error}
            retryLabel={t('entryError.retry')}
            onRetry={retry}
          />
        )}>
          <Component />
        </StreamSafeErrorBoundary>
      </div>
    );
  };

  // A box whose heading names what it edits draws its own title; the rest use their i18n key.
  const groupTitle = (block: Extract<Block, { kind: 'rows' }>) => {
    const Named = block.entries.find(entry => entry.groupTitle)?.groupTitle;
    if (Named) return <Named />;
    return block.group ? t(block.group) : undefined;
  };

  return (
    <div ref={ref}>
      {blocksOf(plain).map((block) =>
        block.kind === 'panel' ? frame(block.entry) : (
          <SettingSection key={block.entries[0].id} title={groupTitle(block)}>
            {block.entries.map(frame)}
          </SettingSection>
        ))}
      {advanced.length > 0 && (
        <SettingFold count={advanced.length} open={open} onToggle={toggle}>
          <SettingSection>{advanced.map(frame)}</SettingSection>
        </SettingFold>
      )}
    </div>
  );
}

/**
 * One settings category, rendered from the catalog. Entries that belong to one agent
 * sit behind the agent switch; the rest are always on the page, above it.
 */
export function CategoryPage({ category }: { category: SettingsCategory }) {
  const scopeKey = useScopeKey();
  const { scope } = useSettings();
  const entries = availableEntries(category.id);
  const agentEntries = entries.filter((entry) => entry.agent);

  return (
    // Keyed by scope and project: an in-flight save stays with the scope where
    // the edit was made, and its draft never shows up under another one. The
    // agent switch sits outside the key, so changing scope keeps the agent on screen.
    <>
      <div key={scopeKey}>
        <EntryBlocks entries={entries.filter((entry) => !entry.agent)} foldId={category.id} />
      </div>
      {agentEntries.length > 0 && (
        <AgentTabs entries={agentEntries}>
          {(shown, agent) => (
            <div key={`${scopeKey}:${agent}`}>
              {agent === 'native' && scope === 'project'
                ? <SharedProfile />
                : <EntryBlocks entries={shown} foldId={`${category.id}:${agent}`} />}
            </div>
          )}
        </AgentTabs>
      )}
    </>
  );
}
