import { PathSettingRow } from './PathSettingRow';
import { SettingKey } from '@/types/settings';
import { MessageType } from '@/shared';

/** Which `node` runs the AI Bridge backend; takes effect after a restart. */
export function NodePathRow() {
  return <PathSettingRow settingKey={SettingKey.NODE_PATH} textKey="cli.nodePath" detectType={MessageType.GET_DETECTED_NODE_PATH} />;
}
