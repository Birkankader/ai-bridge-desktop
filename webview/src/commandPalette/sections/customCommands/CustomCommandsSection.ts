import { PanelSectionId } from '@/types/commandPalette';
import { i18n } from '@/i18n';
import { SectionDef } from '../../SectionDef';

/** `/goal`, the Markdown files the user put in `~/.ai-bridge/commands`, and the skills. */
export class CustomCommandsSection extends SectionDef {
  readonly id = PanelSectionId.CustomCommands;
  // The commands come first: they are what a "/" is typed for. Cursor puts its menus above them, and
  // this list did too, so a bare "/" showed no command at all.
  readonly order = -1;

  get title(): string {
    return i18n.t('commandPalette:sections.customCommands');
  }
}
