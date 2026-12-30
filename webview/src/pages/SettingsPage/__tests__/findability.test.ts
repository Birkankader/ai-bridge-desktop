import { describe, expect, it } from 'vitest';
import { i18n } from '@/i18n';
import { SETTINGS_ENTRIES, searchSettings } from '../catalog';

const tr = i18n.getFixedT('tr', 'settings');

/**
 * What people type when they look for a setting, and the settings that answer it. A query is found
 * when one of them is among the first three results: that is what is read before giving up.
 */
const QUERIES: Array<[query: string, ...ids: string[]]> = [
  // How it looks and reads
  ['koyu tema', 'theme'], ['karanlık mod', 'theme'], ['gece modu', 'theme'], ['dark mode', 'theme'], ['açık tema', 'theme'], ['canlı manzara', 'theme'], ['hareketli arka plan', 'theme'], ['live wallpaper', 'theme'],
  ['yazı boyutu', 'font-size'], ['yazıyı büyüt', 'font-size'], ['font büyütme', 'font-size'], ['harfler küçük', 'font-size'], ['font size', 'font-size'],
  ['dil değiştir', 'ui-language'], ['ingilizce yap', 'ui-language'], ['dili türkçe', 'ui-language'], ['change language', 'ui-language'],
  ['mail özeti dili', 'auto-text-language'], ['notların dili', 'auto-text-language'], ['mail özetleri türkçe', 'auto-text-language'], ['summary language', 'auto-text-language'],
  ['uzun satırlar', 'soft-wrap'], ['satır kaydırma', 'soft-wrap'], ['soft wrap', 'soft-wrap'], ['defter', 'ledger-view'], ['sohbet düzeni', 'ledger-view'],
  // The connection and the model
  ['api key', 'native-api-key'], ['api anahtarı', 'native-api-key'], ['şifre', 'native-api-key'],
  ['model değiştir', 'native-model'], ['varsayılan model', 'native-model', 'default-model'], ['base url', 'native-endpoint', 'api-connection'],
  ['sunucu adresi', 'native-endpoint', 'office-server', 'jira-connection'], ['bağlantı testi', 'native-test'], ['profil ekle', 'native-profiles'],
  ['proxy', 'native-endpoint', 'api-connection'], ['düşünme seviyesi', 'native-reasoning-effort'], ['bağlam boyutu', 'native-context-window'],
  ['sistem promptu', 'native-system-prompt'], ['sistem istemi', 'native-system-prompt'],
  // Sound, sending, chats
  ['bildirim sesi', 'notification-sound'], ['bildirimleri kapat', 'notification-sound'], ['ses', 'notification-sound'], ['notifications', 'notification-sound'],
  ['sesi sustur', 'notification-sound'], ['zil', 'notification-sound'], ['bitince haber ver', 'notification-sound'],
  ['enter ile gönder', 'send-key'], ['gönderme tuşu', 'send-key', 'enter-while-running'], ['sohbet başlığı', 'generate-chat-titles'],
  ['geri alma', 'file-checkpointing'], ['yanıt dili', 'response-language'], ['türkçe cevap', 'response-language'],
  ['eşzamanlı görev', 'concurrent-chats'], ['paralel sohbet', 'concurrent-chats'], ['aynı anda kaç sohbet', 'concurrent-chats'], ['concurrent', 'concurrent-chats'],
  // What it may do
  ['izin sorma', 'default-mode', 'tool-approvals'], ['her seferinde sormasın', 'tool-approvals'], ['onaysız çalıştır', 'default-mode', 'tool-approvals'],
  ['otomatik onay', 'tool-approvals', 'default-mode'], ['auto approve', 'tool-approvals', 'default-mode'], ['komut yasakla', 'permission-rules'],
  ['varsayılan giriş modu', 'default-mode'], ['tam erişim', 'full-access-network', 'default-mode'], ['full access', 'full-access-network', 'default-mode'],
  ['force push', 'app-checks'], ['git reset', 'app-checks'], ['silmeden önce sor', 'app-checks'], ['kilit dosyası', 'app-checks'],
  ['env dosyası', 'read-deny'], ['gizli dosyalar', 'read-deny'],
  ['izin verilen komutlar', 'permission-rules'], ['bilgisayarı kontrol etmesin', 'computer-use', 'computer-use-full-control'], ['tarayıcı uzantısı', 'browser-bridge'],
  // What it can use
  ['mcp ekle', 'mcp-servers'], ['eklenti kur', 'plugins'], ['hook ekle', 'hooks'], ['skill ekle', 'skills'], ['komut ekle', 'commands'],
  ['arama motoru', 'web-search'], ['internette arama', 'web-search'], ['kod biçimlendirme', 'native-formatter'], ['prettier', 'native-formatter'],
  ['hafızayı temizle', 'memory'], ['hafıza', 'memory'], ['jira bağla', 'jira-connection'], ['jira token', 'jira-connection'], ['bitbucket', 'bitbucket-connection'],
  ['otomatik inceleme', 'bitbucket-connection'], ['kendiliğinden inceleme', 'bitbucket-connection'], ['auto review', 'bitbucket-connection'],
  ['klon', 'bitbucket-connection'], ['git remote', 'bitbucket-connection'], ['depo', 'bitbucket-connection'],
  ['confluence', 'confluence-connection'], ['confluence bağla', 'confluence-connection'], ['wiki', 'confluence-connection'], ['changelog', 'confluence-connection'],
  // The app and this computer
  ['güncelleme', 'check-for-updates', 'auto-install-updates'], ['otomatik güncellemeyi kapat', 'auto-install-updates'],
  ['update', 'check-for-updates', 'auto-install-updates'], ['sürüm', 'check-for-updates'], ['hangi sürüm', 'check-for-updates'],
  ['kısayol değiştir', 'shortcuts'], ['klavye', 'shortcuts'], ['keyboard shortcuts', 'shortcuts'],
  ['telefondan kullan', 'remote-access'], ['telefon bağla', 'remote-access'], ['uzaktan erişim', 'remote-access'],
  ['uyku modu', 'keep-awake'], ['bilgisayar uyumasın', 'keep-awake'], ['ekran kapanmasın', 'keep-screen-awake'],
  ['açılışta başlat', 'start-with-system'], ['windows açılınca', 'start-with-system'],
  ['ofisi kapat', 'office'], ['disable office', 'office'], ['ofis sunucusu', 'office-server'], ['ofis adresi', 'office-server'],
  ['durumumu gizle', 'office-status'], ['toplantıda', 'office-status'], ['bilgisayar başında', 'office-status'],
  ['editör seç', 'open-files-with'], ['vscode ile aç', 'open-files-with'], ['terminal', 'terminal-app'], ['diff', 'diff-auto-open'],
  ['token kullanımı', 'native-usage'], ['ne kadar harcadım', 'native-usage'], ['maliyet', 'native-usage'],
  ['son hatalar', 'native-monitor'], ['başarısız', 'native-monitor'], ['last errors', 'native-monitor'],
  ['jeton', 'native-usage'], ['belirteç kullanımı', 'native-usage'], ['kişisel erişim belirteci', 'jira-connection'],
  ['mikrofon', 'voice-microphone', 'native-transcription-model'], ['sesle yazma', 'native-transcription-model'], ['sesli kontrol', 'voice-control'],
  ['konuşma dili', 'voice-language'], ['dikte dili', 'native-transcription-model'], ['spoken language', 'native-transcription-model'],
  ['uyandırma kelimesi', 'voice-wake-word'], ['wake word', 'voice-wake-word'],
  // The names the pages had before: somebody who knows one types it
  ['cihazlar ve sistem', 'remote-access', 'start-with-system'], ['devices & system', 'remote-access', 'start-with-system'],
  ['hakkında ve tanılama', 'about-app', 'check-for-updates'], ['about & diagnostics', 'about-app', 'check-for-updates'], ['tanılama', 'dev-tools'],
  ['entegrasyonlar', 'jira-connection', 'bitbucket-connection'], ['integrations', 'jira-connection', 'bitbucket-connection'],
  ['düzenleyici', 'open-files-with'], ['düzenleyici ve değişiklikler (diff)', 'diff-auto-open', 'open-files-with'], ['editor & diff', 'diff-auto-open', 'open-files-with'],
  ['log', 'dev-tools'], ['veri gizliliği', 'privacy'], ['lisans', 'about-app'], ['yardım', 'about-app'], ['help', 'about-app'],
];

describe('finding a setting by the words people type', () => {
  it.each(QUERIES)('%s', (query, ...wanted) => {
    const first = searchSettings(query, tr, SETTINGS_ENTRIES).items.slice(0, 3).map(entry => entry.id);
    expect(first.some(id => wanted.includes(id)), `"${query}" finds ${first.join(', ') || 'nothing'}`).toBe(true);
  });
});
