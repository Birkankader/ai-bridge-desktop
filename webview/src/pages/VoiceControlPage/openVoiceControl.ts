import toast from 'react-hot-toast';
import { getBridge } from '@/api/bridge/Bridge';
import { isRemotePage } from '@/config/environment';
import { MessageType } from '@/shared';

/** Only Windows has it, and only for whoever sits at the computer. */
export function hasVoiceControl(): boolean {
  return !isRemotePage() && /Windows/i.test(navigator.userAgent);
}

/** Shows the voice control bar, from the rail, the palette, the Guide or Settings. */
export function openVoiceControl(): void {
  getBridge().request(MessageType.OPEN_VOICE_CONTROL, {}).catch((failure: unknown) => {
    toast.error(failure instanceof Error ? failure.message : String(failure));
  });
}
