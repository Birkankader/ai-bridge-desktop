import { SettingSection } from '../common';
import { AllProjectsNote } from '../common/AllProjectsNote';
import { NativeConnectionTitle } from './NativeConnectionTitle';

/** What "This project" shows of the built-in agent: whose profile its chats start from, and where it is edited. */
export function SharedProfile() {
  return (
    <SettingSection title={<NativeConnectionTitle />}>
      <AllProjectsNote rest={false} />
    </SettingSection>
  );
}
