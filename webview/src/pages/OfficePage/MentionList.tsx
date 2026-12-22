import { useTranslation } from '@/i18n';
import { shownState, type OfficePerson } from './officeTypes';

/** The id of the option at `index` of the list `id`, for `aria-activedescendant`. */
export function mentionOptionId(id: string, index: number): string {
  return `${id}-${index}`;
}

interface Props {
  id: string;
  people: OfficePerson[];
  /** The option the arrows are on. */
  active: number;
  onActive: (index: number) => void;
  onPick: (person: OfficePerson) => void;
}

/** The people the chat bar offers while a name is typed after an `@`, over the bar. */
export function MentionList({ id, people, active, onActive, onPick }: Props) {
  const { t } = useTranslation('office');
  return (
    <ul
      id={id}
      role="listbox"
      aria-label={t('chat.mention.list')}
      className="absolute inset-x-0 bottom-full z-10 m-0 mb-1.5 list-none rounded-[12px] border border-border-subtle bg-surface-overlay p-1 shadow-token-md"
    >
      {people.map((person, index) => (
        <li
          key={person.id}
          id={mentionOptionId(id, index)}
          role="option"
          aria-selected={index === active}
          data-office-mention={person.id}
          // The box keeps the focus.
          onMouseDown={event => event.preventDefault()}
          onMouseMove={() => { if (index !== active) onActive(index); }}
          onClick={() => onPick(person)}
          className={`flex h-8 cursor-pointer items-center gap-2 rounded-[8px] px-2.5 text-label text-text-primary ${index === active ? 'bg-accent-primary-subtle' : ''}`}
        >
          <span aria-hidden="true" className="text-accent-primary-hover">@</span>
          <span className="min-w-0 flex-1 truncate">{person.name}</span>
          <span className="shrink-0 text-caption text-text-tertiary">{t(`states.${shownState(person)}`)}</span>
        </li>
      ))}
    </ul>
  );
}
