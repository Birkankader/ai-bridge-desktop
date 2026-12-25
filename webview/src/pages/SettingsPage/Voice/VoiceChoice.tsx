import { Select } from '@/components/Select';
import { useTranslation } from '@/i18n';

/** One of a few known values, each named `settings.<name>_<value>`. */
export function VoiceChoice<T extends string>({ name, known, value, onChange }: {
  name: 'mouse' | 'skin' | 'place' | 'markSize' | 'markColour';
  known: readonly T[];
  value: T;
  onChange: (value: T) => void;
}) {
  const { t } = useTranslation('voice');
  return (
    <Select ariaLabel={t(`settings.${name}`)} value={value} onChange={chosen => onChange(chosen as T)}
      options={known.map(id => ({ value: id, label: t(`settings.${name}_${id}` as 'settings.skin_app') }))} />
  );
}
