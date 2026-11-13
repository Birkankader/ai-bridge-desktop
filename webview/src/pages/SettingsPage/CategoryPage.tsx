import { useEffect, useRef } from 'react';
import { SettingSection } from './common';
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

/** A run of entries in their boxes. */
function EntryBlocks({ entries }: { entries: SettingEntry[] }) {
  const { t } = useTranslation('settings');
  const { target } = useSettingsSearch();
  const ref = useRef<HTMLDivElement>(null);
  const shown = entries.map((entry) => entry.id).join(' ');

  // Arriving from a search result: bring the setting into view and onto its control.
  useEffect(() => {
    if (!target) return;
    const frame = ref.current?.querySelector<HTMLElement>(`[data-setting-id="${target.id}"]`);
    if (!frame) return;
    frame.scrollIntoView?.({ block: 'center' });
    (frame.querySelector<HTMLElement>(CONTROL) ?? frame).focus({ preventScroll: true });
  }, [target, shown]);

  const frame = (entry: SettingEntry) => {
    const Component = entry.component;
    return (
      <div
        key={entry.id}
        data-setting-id={entry.id}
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
      {blocksOf(entries).map((block) =>
        block.kind === 'panel' ? frame(block.entry) : (
          <SettingSection key={block.entries[0].id} title={groupTitle(block)}>
            {block.entries.map(frame)}
          </SettingSection>
        ))}
    </div>
  );
}

/**
 * One settings category, rendered from the catalog. Entries that belong to one agent
 * sit behind the agent switch; the rest are always on the page, above it.
 */
export function CategoryPage({ category }: { category: SettingsCategory }) {
  const scopeKey = useScopeKey();
  const entries = availableEntries(category.id);
  const agentEntries = entries.filter((entry) => entry.agent);

  return (
    // Keyed by scope and project: an in-flight save stays with the scope where
    // the edit was made, and its draft never shows up under another one. The
    // agent switch sits outside the key, so changing scope keeps the agent on screen.
    <>
      <div key={scopeKey}>
        <EntryBlocks entries={entries.filter((entry) => !entry.agent)} />
      </div>
      {agentEntries.length > 0 && (
        <AgentTabs entries={agentEntries}>
          {(shown, agent) => (
            <div key={`${scopeKey}:${agent}`}>
              <EntryBlocks entries={shown} />
            </div>
          )}
        </AgentTabs>
      )}
    </>
  );
}
