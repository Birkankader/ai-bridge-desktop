import { SettingKey } from '@/types/settings';
import { ModelListRow } from './ModelListRow';

/**
 * Models that do not read images. Their images (and computer-use screenshots)
 * go as a text description the backend makes: OCR text, layout and colors.
 */
export function TextOnlyModelsRow() {
  return (
    <ModelListRow
      settingKey={SettingKey.TEXT_ONLY_MODELS}
      label="general.textOnlyModels.label"
      description="general.textOnlyModels.description"
      placeholder="general.textOnlyModels.placeholder"
    />
  );
}
