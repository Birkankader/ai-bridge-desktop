# İşlem sürerken mesaj gönderme

Yeni bir mesaj, çalışan işlemi durdurmaz. A çalışırken B, C ve D gönderilirse
üçü de ayrı ayrı kuyruğa eklenir; A tamamlandıktan sonra seçilen sırayla çalışır.
Her mesaj kendi eklerini, modelini ve izin modunu korur.

Kuyruk, yazı alanının hemen üstünde daha dar, katmanlı bir karttır. Başlık metni
yerine kuyruk simgesi, mesaj sayısı ve satır numaraları kullanılır. Satırlar tek
satırlık önizleme gösterir; uzun kuyruk kartın içinde kayar. Kart tek satıra
daraltılabilir. Kuyruk boşalınca kaybolur.

- Tutamacı sürükleyerek veya satırın üç nokta menüsündeki oklarla sırayı değiştir.
- Satır numaralarına basarak birden fazla mesaj seç; üstteki birleştirme simgesine
  basınca seçilen metinler mevcut kuyruk sırasıyla, ekleriyle birlikte tek işe
  dönüşür. İlk seçili işin konumu korunur. Farklı model/izin modlarıyla gönderilen
  işler ve slash komutları birleştirilmez; hata halinde mesajlar korunur.
- Çarpı yalnızca o mesajı iptal eder. Satır menüsündeki “Şimdi ilet” mesajı
  dosya/kod bağlamı ve ekleriyle çalışmakta olan Claude CLI'a gönderir. Claude bunu mevcut araç adımını kesmeden,
sonraki uygun adımda tüketir. Son yanıt bitmek üzereyse mesaj hemen ardından
ayrı bir yanıt başlatabilir. Bu eylem aktif oturumun modelini veya izin modunu
değiştirmez; sırada normal gönderim bu tercihleri uygulamaya devam eder.

İletilen mesaj, CLI tüketimini doğrulayana kadar “İletiliyor…” görünür; aynı
mesaj tekrar iletilemez veya normal kuyruk iptaliyle geri çekilemez. Onay
geldiğinde konuşmaya eklenir. Aktif yanıt ancak bu güvenli sınırda bölünür;
araç parametreleri ve önceki çıktı korunur. Sonradan yazılan yeni bir mesaj
ayrı sırada bekler. Normal sıraya alınan mesajlar, iletilmekte olan mesajın
yerine geçmez. İletilmeye başlanmış mesajlar sıralanamaz veya birleştirilemez. Ana Durdur düğmesi veya Escape çalışan işlemi ve bu oturumdaki
bekleyen mesajları iptal eder. CLI içinde henüz tüketilmemiş bir yönlendirme
varsa, onun sonradan başlamaması için bu açık durdurma işlemi CLI sürecini de
kapatır; sonraki gönderim oturumu yeniden açar.

Kuyruk backend tarafından yönetilir ve aynı oturuma bağlı sekmeler arasında
ortaktır. Yeni bir görünüm aynı oturumu açtığında kuyruk sırasını ve mesajları
geri yükler. Başka oturumların mesajları ve sistem görevlerinin yerleri korunur.
Sıralama sırasında kuyruk değişirse eski istek reddedilir; güncel sıra korunur. Boş görev
yeri bekleyen yeni bir oturumda, slash komutlarında ve API toparlanması sırasında
yönlendirme kullanılmaz; mesaj normal sırada kalır. İç sistem bildirimlerinin
kuyruğu korunur. Bekleyen mesajlar backend belleğinde tutulur; backend yeniden
başlarsa kalıcı olarak geri yüklenmez.

Otomatik açık dosya etiketi yalnızca chatbox içinde gösterilir. Konuşmadaki
tekrar kaldırılmıştır; IDE bağlamı CLI'a iletilmeye devam eder. Seçili kod ve
elle eklenen dosyalar konuşmada korunur.

Yönlendirme, CLI'ın stream-json kullanıcı mesajları ve --replay-user-messages
tüketim bildirimlerini kullanır. İlk result olayı, henüz tüketilmemiş bir
yönlendirme varsa görev kotasını serbest bırakmaz. Süreç kapanması ve yazma
hataları otomatik çift gönderime yol açmaz.

Doğrulama: çoklu gönderim, sıralı çalışma, seçili birleştirme, ek/bağlam
korunması, eski sıra istekleri, toparlanma ve yönlendirme testleri. Gerçek WebView,
yerel ve yalıtılmış CLI taklidiyle tarayıcıda sınandı. Kurumun Windows IDE'si ve
canlı API'si bu doğrulamalara dahil değildir.
