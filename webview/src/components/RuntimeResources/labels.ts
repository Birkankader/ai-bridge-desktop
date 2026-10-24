import { useTranslation } from '@/i18n';

const en = {
  title: 'Resources & tasks', close: 'Close', backend: 'Backend', cli: 'Claude processes', cpu: 'CPU', memory: 'Memory',
  limit: 'Concurrent tasks', limitHint: 'Applies to all sessions in this backend. Running turns finish when you lower the limit.',
  active: 'Active', queued: 'Queued', starting: 'Starting', running: 'Running', stopping: 'Stopping', completed: 'Completed', cancelled: 'Cancelled', failed: 'Failed',
  cancel: 'Cancel', stop: 'Stop', empty: 'No active or queued tasks.', noCli: 'No Claude processes are running.',
  sampling: 'CPU needs two samples. 100% means one CPU core. Memory includes CLI child processes.',
  local: 'Measured locally while this panel is visible: backend and CLI process trees. IDE/JVM and JCEF/browser memory are not included. Unavailable values appear as —.', updated: 'Updated', loading: 'Loading resources…',
  process: 'Process', disconnected: 'Connection unavailable', connectedViews: 'Connected chat views',
  queuedHint: 'Waiting for a free task slot', startingHint: 'Starting Claude', cancelledHint: 'Queued task cancelled',
  queue: 'Queued messages', select: 'Select message', merge: 'Merge selected messages',
  moveUp: 'Move up', moveDown: 'Move down', drag: 'Drag to reorder', actions: 'Message actions',
  expand: 'Expand queue', collapse: 'Collapse queue',
  steer: 'Send now', steerHint: 'Claude stops the reply it is thinking or writing and reads this now. A running tool finishes first.', delivering: 'Delivering…', queuedAttachment: 'Message with attachment',
};
const tr: typeof en = {
  title: 'Kaynaklar ve görevler', close: 'Kapat', backend: 'Arka uç', cli: 'Claude işlemleri', cpu: 'CPU', memory: 'Bellek',
  limit: 'Eşzamanlı görev', limitHint: 'Bu arka uçtaki tüm oturumlara uygulanır. Sınırı düşürmek çalışan görevleri durdurmaz.',
  active: 'Etkin', queued: 'Sırada', starting: 'Başlatılıyor', running: 'Çalışıyor', stopping: 'Durduruluyor', completed: 'Tamamlandı', cancelled: 'İptal edildi', failed: 'Başarısız',
  cancel: 'İptal et', stop: 'Durdur', empty: 'Etkin veya sırada görev yok.', noCli: 'Çalışan Claude işlemi yok.',
  sampling: 'CPU için iki ölçüm gerekir. %100 bir CPU çekirdeğidir. Bellek Claude alt işlemlerini içerir.',
  local: 'Panel görünürken arka uç ve CLI süreç ağaçları yerel olarak ölçülür. IDE/JVM ve JCEF/tarayıcı belleği dahil değildir. Ölçülemeyen değerler — olarak gösterilir.', updated: 'Güncelleme', loading: 'Kaynaklar yükleniyor…',
  process: 'İşlem', disconnected: 'Bağlantı yok', connectedViews: 'Bağlı sohbet görünümleri',
  queuedHint: 'Boş görev yeri bekleniyor', startingHint: 'Claude başlatılıyor', cancelledHint: 'Sıradaki görev iptal edildi',
  queue: 'Bekleyen mesajlar', select: 'Mesajı seç', merge: 'Seçili mesajları birleştir',
  moveUp: 'Yukarı taşı', moveDown: 'Aşağı taşı', drag: 'Sıralamak için sürükle', actions: 'Mesaj işlemleri',
  expand: 'Kuyruğu aç', collapse: 'Kuyruğu daralt',
  steer: 'Şimdi ilet', steerHint: 'Claude düşündüğü ya da yazdığı cevabı bırakıp bunu hemen okur. Çalışan bir araç önce tamamlanır.', delivering: 'İletiliyor…', queuedAttachment: 'Ekli mesaj',
};
export function useRuntimeLabels() {
  const { i18n } = useTranslation();
  return i18n.language?.startsWith('tr') ? tr : en;
}
