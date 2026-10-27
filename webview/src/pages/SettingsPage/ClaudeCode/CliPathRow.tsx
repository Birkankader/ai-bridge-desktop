import { PathSettingRow } from './PathSettingRow';
import { SettingKey } from '@/types/settings';
import { MessageType } from '@/shared';

/** Which `claude` executable AI Bridge runs. */
export function CliPathRow() {
  return <PathSettingRow settingKey={SettingKey.CLI_PATH} textKey="cli.path" detectType={MessageType.GET_DETECTED_CLI_PATH} />;
}
