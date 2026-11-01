// Section definitions
export { ContextSection } from './context/ContextSection';
export { QuickRequestsSection } from './quickRequests/QuickRequestsSection';
export { ModelSection } from './model/ModelSection';
export { CustomizeSection } from './customize/CustomizeSection';
export { CustomCommandsSection } from './customCommands/CustomCommandsSection';
export { SlashCommandsSection, ClearCommand, CliPassthroughCommand, ModelSlashCommand, ControlRequestSlashCommand, buildControlRequestCommands } from './slashCommands';
export { SettingsSection } from './settings/SettingsSection';
export { SupportSection } from './support/SupportSection';

// Section item factories (built on demand so labels resolve on the current
// locale after i18n init, not captured at module load).
export { getContextItems } from './context/items';
export { getQuickRequestItems } from './quickRequests/items';
export { getModelItems } from './model';
export { getCustomizeItems } from './customize/items';
export { getSettingsItems } from './settings/items';
export { getSupportItems } from './support/items';
export { getCustomCommandItems } from './customCommands/items';
