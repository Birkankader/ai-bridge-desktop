import { useTranslation } from '@/i18n';

export function useComposerLabels() {
  const { i18n } = useTranslation();
  return i18n.language?.startsWith('tr')
    ? { open: 'Mesaj yaz', collapse: 'Mesaj alanını küçült', commands: 'Komutlar', commandsHint: 'Komutlar ve ayarlar — mesaj alanına / yazarak da açılır', draft: 'Taslak var' }
    : { open: 'Write a message', collapse: 'Collapse message area', commands: 'Commands', commandsHint: 'Commands and settings — or type / in the message box', draft: 'Draft saved' };
}
