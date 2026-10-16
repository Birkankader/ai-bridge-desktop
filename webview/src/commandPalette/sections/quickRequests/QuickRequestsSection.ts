import { PanelSectionId } from '@/types/commandPalette';
import { i18n } from '@/i18n';
import { SectionDef } from '../../SectionDef';

export class QuickRequestsSection extends SectionDef {
  readonly id = PanelSectionId.QuickRequests;
  // Right after Context: the requests act on the code the user has in hand.
  readonly order = 0.5;

  get title(): string {
    return i18n.t('commandPalette:sections.quickRequests');
  }
}
