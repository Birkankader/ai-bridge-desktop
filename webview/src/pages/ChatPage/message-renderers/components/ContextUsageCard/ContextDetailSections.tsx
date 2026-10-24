import React from 'react';
import { useTranslation } from '@/i18n';
import { ContextUsage } from '@/utils/parseContextUsage';
import { ContextTreeSection } from './ContextTreeSection';
import { ContextMcpSection } from './ContextMcpSection';
import { buildAgentGroups, buildMemoryGroups, buildSkillGroups } from './treeModel';

interface Props {
  data: ContextUsage;
}

// Reconstructed detail-section subtitles (absent from the CLI markdown; these
// mirror the native TUI's source-path captions). Paths and commands stay literal;
// the MCP caption is a sentence and is translated.
const SUBTITLE = {
  agents: '.claude/agents/',
  memory: '/memory',
  skills: '/skills',
};

/**
 * The stacked detail sections beneath the context grid. The render order is
 * fixed to match the native TUI — MCP Tools → Custom Agents → Memory Files →
 * Skills — regardless of where those sections appeared in the CLI markdown
 * (only the order *between* sections is normalized; items within each section
 * keep the CLI's original order). MCP Tools renders as collapsible per-server
 * groups; the rest are static trees. Each section renders nothing when empty.
 */
export const ContextDetailSections: React.FC<Props> = (props: Props) => {
  const { data } = props;
  const { t } = useTranslation('chat');
  return (
    <>
      <ContextMcpSection title={t('contextUsage.sections.mcpTools')} subtitle={t('contextUsage.sections.mcpSubtitle')} tools={data.mcpTools} />
      <ContextTreeSection
        title={t('contextUsage.sections.customAgents')}
        subtitle={SUBTITLE.agents}
        groups={buildAgentGroups(data.customAgents)}
      />
      <ContextTreeSection
        title={t('contextUsage.sections.memoryFiles')}
        subtitle={SUBTITLE.memory}
        groups={buildMemoryGroups(data.memoryFiles)}
      />
      <ContextTreeSection
        title={t('contextUsage.sections.skills')}
        subtitle={SUBTITLE.skills}
        groups={buildSkillGroups(data.skills)}
      />
    </>
  );
};
