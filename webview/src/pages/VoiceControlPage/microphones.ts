/** The microphones by name; empty names while the page may not use one yet. */
export async function microphoneNames(): Promise<string[]> {
  const devices = await navigator.mediaDevices?.enumerateDevices?.() ?? [];
  const names = devices
    .filter(device => device.kind === 'audioinput' && !['default', 'communications'].includes(device.deviceId))
    .map(device => device.label);
  return [...new Set(names)];
}

const SOUND: MediaTrackConstraints = { echoCancellation: true, noiseSuppression: true, autoGainControl: true, channelCount: 1 };

/**
 * Opens the microphone of that name, or the system's own choice when the name is empty or that
 * microphone is not there now. Devices are kept by name: their ids change when the web view's data does.
 */
export async function openMicrophone(name: string): Promise<MediaStream> {
  const stream = await navigator.mediaDevices.getUserMedia({ audio: SOUND });
  if (!name || stream.getAudioTracks()[0]?.label === name) return stream;
  // The names are known only once a microphone was allowed, which it is now.
  const wanted = (await navigator.mediaDevices.enumerateDevices())
    .find(device => device.kind === 'audioinput' && device.label === name);
  if (!wanted) return stream;
  try {
    const chosen = await navigator.mediaDevices.getUserMedia({ audio: { ...SOUND, deviceId: { exact: wanted.deviceId } } });
    stream.getTracks().forEach(track => track.stop());
    return chosen;
  } catch {
    return stream;
  }
}
