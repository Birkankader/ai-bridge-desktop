# API hatalarında otomatik devam ve bağlam bütçesi

AI Bridge, kullanıcı mesajı için yürütülen görev sona ererken gerçek bir API hatası
tespit ederse aynı oturumda sınırlı bir kurtarma akışı çalıştırır:

1. Bekle ve `continue` gönder. Süreç kapanmışsa aynı oturum `--resume` ile açılır.
2. Devam denemesi de başarısızsa bekle ve `/compact` gönder.
3. CLI, compact sınırını ve başarılı komut sonucunu bildirdikten sonra `continue`
   gönder. Compact başarısızsa devam mesajı gönderilmez.

Bir kullanıcı mesajı için en fazla bir devam denemesi, bir compact ve compact
sonrası bir devam yapılır. Hata sürerse kullanıcıya bildirilir. 400 bağlam
hatasında ilk bekleme 2 saniye, 5xx hatalarında 5 saniye, 429 hatalarında en az
60 saniyedir. İkinci bekleme iki katıdır. Bildirilen `Retry-After` süresinden
önce deneme yapılmaz. Sıfırlanma saati bulunan abonelik limitlerini mevcut
zamanlanmış devam özelliği yönetir.

Durdur düğmesi ve görev listesindeki Durdur, bekleyen denemeyi iptal eder.
Oturum kapatıldığında veya backend kapanırken kurtarma zamanlayıcıları temizlenir.
Kurtarma sürerken sıradaki kullanıcı mesajı aynı görev kuyruğunda bekler.
401/403, bağlamla ilgisiz 400, araç hataları ve normal yanıtlarda alıntılanan
API hata metinleri otomatik kurtarma başlatmaz.

## Bağlam taşmasını önleme

Kapasite, aktif modelin CLI `modelUsage.contextWindow` bilgisinden ve varsa
yerel Claude ayarlarındaki `CLAUDE_CODE_MAX_CONTEXT_TOKENS` değerinden okunur.
API hata mesajında daha düşük bir gerçek sınır bildirirse bu değer önceliklidir.
Öğrenilen sınırlar bağlantı ve model bazında yedi gün saklanır; önbellekte
konuşma, API anahtarı veya açık model/bağlantı adı bulunmaz.

Son ana model isteğinin giriş, önbellek okuma/yazma ve üretilen çıktı tokenları
izlenir. Toplam faturalandırma kullanımından bağlam büyüklüğü çıkarılmaz.
Normal compact eşiği pencerenin %75'idir. İstenen çıktı ve 8.000 token güvenlik
payı daha erken compact gerektiriyorsa eşik düşürülür. Kurum bağlantılarında
çıktı bütçesi de küçültülür: bilinen pencerenin en fazla %10'u ve kullanılabilir
alan; kurumun gerçek sınırı henüz doğrulanmadıysa en fazla 8.192 çıktı tokenı.
CLI'nin daha büyük yerleşik model kapasitesi bildirmesi, bu başlangıç korumasını
tek başına gevşetmez.

Native CLI için `CLAUDE_CODE_AUTO_COMPACT_WINDOW` ve
`CLAUDE_AUTOCOMPACT_PCT_OVERRIDE` oturuma özel uygulanır. Böylece CLI, uzun araç
döngülerinde de daha erken özetleme yapabilir. Backend ayrıca tur sonunda ve
bir sonraki mesaj gönderilmeden önce bütçeyi kontrol eder. Yeni mesajdan önce
compact gerekiyorsa, tamamlanınca kullanıcının özgün mesajı ve ekleri gönderilir.
Tur sonunda otomatik compact yapıldığında devam komutu `continue` olur.

Bu ayarlar CLI'ye `--settings` ile geçici bir UTF-8 JSON dosyası üzerinden
aktarılır. Komut satırına doğrudan JSON yazılması, Windows başlatıcısında
tırnakların kaybolmasına ve `Invalid JSON provided to --settings` hatasına yol
açıyordu. Windows dosya yolu tırnaklı ortam değişkeni üzerinden aktarılır;
JSON dosyası süreç kapanana kadar tutulur ve kapanışta temizlenir. Kullanıcının
mevcut ayar dosyası bu işlem için değiştirilmez.

Yeni mesaj için UTF-8 boyutuna dayanan ihtiyatlı bir tahmin kullanılır; bu kesin
token sayımı değildir. Tek başına bütçeyi aşabilecek metin reddedilir ve
kısaltılması veya dosyanın yoluyla eklenmesi istenir. Kullanıcı metni sessizce
kesilmez. Konuşma JSONL dosyası backend tarafından yeniden yazılmaz.

## Sınırlar ve doğrulama

Kurumun uyguladığı sınır CLI model tablosundan farklı olabilir. Sunucu bu
kapasiteyi önceden bildirmiyorsa ilk bağlam hatasını tamamen önleme garantisi
yoktur. Bilinen sınır, mevcut Claude ayarlarının `env` alanında
`CLAUDE_CODE_MAX_CONTEXT_TOKENS` olarak verilebilir; örneğin `"126000"`.
Native compact desteği CLI sürümüne bağlıdır. Yerelde kurulu sürüm 2.1.220'dir.
Compact da API'yi kullanır; API hizmet dışıysa veya mevcut bağlam özetleme
isteğine bile sığmıyorsa otomatik kurtarma başarısız olabilir.

Otomatik testler gerçek kullanıcı API'sine bağlanmadan hata sınıflandırmasını,
token bütçesini, kalıcılığı, süreç yeniden başlatmayı, görev sırasını ve iptali
kontrol eder. Kurum Windows bilgisayarında canlı API testi ayrıca yapılmalıdır.

Uygulama için doğrulanan resmi başvurular:
[gateway sınırları](https://code.claude.com/docs/en/llm-gateway-connect),
[CLI ortam değişkenleri](https://code.claude.com/docs/en/env-vars).
