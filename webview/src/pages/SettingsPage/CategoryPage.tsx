import { useEffect, useRef } from 'react';
import { SettingSection } from './common';
import { useScopeKey } from './common/useScopeKey';
import { useTranslation } from '@/i18n';
import { availableEntries, type SettingEntry, type SettingsCategory } from './catalog';
import { useSettingsSearch } from './SettingsSearch';

type Block =
  | { kind: 'rows'; group?: string; entries: SettingEntry[] }
  | { kind: 'panel'; entry: SettingEntry };

/** Consecutive rows of the same group share one box; a panel brings its own. */
function blocksOf(entries: SettingEntry[]): Block[] {
  const blocks: Block[] = [];
  for (const entry of entries) {
    const last = blocks[blocks.length - 1];
    if (entry.kind === 'panel') blocks.push({ kind: 'panel', entry });
    else if (last?.kind === 'rows' && last.group === entry.group) last.entries.push(entry);
    else blocks.push({ kind: 'rows', group: entry.group, entries: [entry] });
  }
  return blocks;
}

const CONTROL = 'input:not([disabled]),select:not([disabled]),textarea:not([disabled]),button:not([disabled])';

/** One settings category, rendered from the catalog. */
export function CategoryPage({ category }: { category: SettingsCategory }) {
  const { t } = useTranslation('settings');
  const { target } = useSettingsSearch();
  const scopeKey = useScopeKey();
  const ref = useRef<HTMLDivElement>(null);

  // Arriving from a search result: bring the setting into view and onto its control.
  useEffect(() => {
    if (!target) return;
    const frame = ref.current?.querySelector<HTMLElement>(`[data-setting-id="${target.id}"]`);
    if (!frame) return;
    frame.scrollIntoView?.({ block: 'center' });
    (frame.querySelector<HTMLElement>(CONTROL) ?? frame).focus({ preventScroll: true });
  }, [target, category.id]);

  const frame = (entry: SettingEntry) => {
    const Component = entry.component;
    return (
      <div
        key={entry.id}
        data-setting-id={entry.id}
        tabIndex={-1}
        className={`workbench-setting-entry${target?.id === entry.id ? ' workbench-setting-match' : ''}`}
      >
        <Component />
      </div>
    );
  };

  return (
    // Keyed by scope and project: an in-flight save stays with the scope where
    // the edit was made, and its draft never shows up under another one.
    <div ref={ref} key={scopeKey}>
      {blocksOf(availableEntries(category.id)).map((block) =>
        block.kind === 'panel' ? frame(block.entry) : (
          <SettingSection key={block.entries[0].id} title={block.group && t(block.group)}>
            {block.entries.map(frame)}
          </SettingSection>
        ))}
    </div>
  );
}
