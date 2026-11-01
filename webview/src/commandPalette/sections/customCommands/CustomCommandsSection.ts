import { PanelSectionId } from '@/types/commandPalette';
import { i18n } from '@/i18n';
import { SectionDef } from '../../SectionDef';

/** "Your commands": the Markdown files the user put in `~/.ai-bridge/commands`. */
export class CustomCommandsSection extends SectionDef {
  readonly id = PanelSectionId.CustomCommands;
  readonly order = 3;
  readonly scrollable = true;
  readonly maxHeight = 240;

  get title(): string {
    return i18n.t('commandPalette:sections.customCommands');
  }
}
