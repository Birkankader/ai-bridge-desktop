import { PanelSectionId } from '@/types/commandPalette';
import { i18n } from '@/i18n';
import { SectionDef } from '../../SectionDef';

/** The commands the agent of the chat reported, and the ones the app runs for it. */
export class SlashCommandsSection extends SectionDef {
  readonly id = PanelSectionId.SlashCommands;
  // Commands first, as CustomCommandsSection says.
  readonly order = -2;

  get title(): string {
    return i18n.t('commandPalette:sections.slashCommands');
  }
}
