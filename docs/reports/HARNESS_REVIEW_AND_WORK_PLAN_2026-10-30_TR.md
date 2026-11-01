# AI Bridge harness değerlendirmesi ve çalışma planı

Tarih: 30 Ekim 2026. İncelenen kaynak: `94a5a22`. Hedef okuyucu: geliştirmeyi yapacak kişi ve sonuçları kabul edecek proje sahibi.

AI Bridge, kendi model–araç döngüsünü, izinlerini, oturum geçmişini ve alt görevlerini yöneten gerçek bir agent harness. Yürütme güvenliği ve denetlenebilirlik güçlü; uzun oturum performansı ve gerçek görev başarısının ölçülmesi aynı olgunlukta değil.

Önerilen sıra: **sözleşme hatalarını düzelt → değerlendirmeyi güvenilir yap → hedef gateway'i doğrula → uzun oturumları hızlandır → bağlam ve komut yeteneklerini tamamla → kontrollü otonomiyi genişlet.** İlk teslimat W1–W4 olmalı; W0 başlangıç kaydını oluşturur.

Bu rapor iki incelemenin birleşik değerlendirmesidir. Tamamlanmış geliştirme kaydı değildir; aşağıdaki işler henüz uygulanmadı. Kullanım varsayımı tek kullanıcının birkaç pencere, uzun sohbetler ve eşzamanlı alt görevlerle çalıştığı masaüstü ürünüdür. Gözetimsiz ve güvenilmeyen işlerin çalıştırıldığı çok kullanıcılı bir servis varsayılmamıştır.

## Mimari değerlendirme

| Alan | Değerlendirme |
|---|---|
| Katman sınırları | Rust core yürütmeyi, Host ortam işlemlerini, React sunumu sahipleniyor. Bu masaüstü ürün için tek süreç mimarisi uygun. |
| Runtime bağımsızlığı | Native ve CLI akışları ortak oturum işlemleri üzerinden yönlendiriliyor; native kayıtlar Claude olaylarına dönüştürülmüyor. |
| İşlem güvenliği | Hazırlama, tam onay, kalıcı niyet kaydı ve yürütme sırası doğru. Eski onay ve değişmiş dosya tabanı denetleniyor. |
| Kurtarma | Sonucu belirsiz işlemleri tekrar çalıştırmamak, geçmişi korumak ve inceleme gerektiren durumları göstermek güçlü tercihler. |
| Alt görevler | Sahiplik, bütçe, iptal, sonuç kaydı ve ayrı worktree birlikte tasarlanmış. |
| Bağlam yönetimi | Ham geçmişi koruyup modele gönderilen bağlamı ayrı üretmek doğru; yerel işleme ve bellek maliyeti büyüyor. |
| Kalite ölçümü | Mekanik doğruluk testleri güçlü bir temel. Gerçek modelin görevi başarıyla tamamladığına ilişkin ölçüm henüz yeterli değil. |

Temel kaynaklar: [Engine](../../desktop/crates/ai-bridge-core/src/engine/mod.rs), [araç hazırlama ve yürütme](../../desktop/crates/ai-bridge-core/src/native/tools/mod.rs), [native runtime](../../desktop/crates/ai-bridge-core/src/native/mod.rs), [delegation](../../desktop/crates/ai-bridge-core/src/native/delegation/mod.rs), [runtime sözleşmesi](../desktop/NATIVE_RUNTIME.md).

Bu ürün kullanıcı onayıyla çalışan yerel bir coding harness'tır. Shell ve MCP işlemleri işletim sistemi düzeyinde sandbox içinde değildir; worktree de böyle bir güvenlik sınırı sağlamaz. Daha geniş otonomi tasarlanırken bu sınır değişmiş gibi davranılmamalıdır.

## İkinci incelemenin değerlendirilmesi

| Görüş | Birleşik değerlendirme |
|---|---|
| Belirsiz sonuçlar, kalıcı niyet kaydı ve onay bağlama güçlü | Katılıyoruz. Bunlar yeni özellikler uğruna gevşetilmemesi gereken temel sözleşmeler. |
| Tek protokol desteği bağımsızlık iddiasını çürütüyor | Harici agent/SDK bağımsızlığı ile çoklu model protokolü desteği farklı konular. Tek belgelenmiş protokol kullanmak mevcut bağımsızlık kararına aykırı değil. Gerçek gateway uyumluluğunun kanıtlanmamış olması önemli. |
| `protocol` alanının davranışta karşılığı yok | Alan doğrulanıyor; desteklenmeyen protokol reddediliyor. Çoklu protokol adaptörü veya otomatik protokol seçimi yok. |
| Policy ve üç platformlu sandbox ilk öncelik olmalı | Gözetimli masaüstü kullanımında bunlar genişleme işi. Gözetimsiz çalıştırma hedeflenirse sandbox, geniş komut yetkisi vermenin ön koşulu olur. Mevcut doğruluk sorunlarından önce büyük bir altyapı programına dönüşmemeli. |
| Nested kurallar, build ortamı ve uzun süreçler eksik | Gerçek coding görevlerini etkileyen somut ihtiyaçlar. Genel bir plugin framework'ünden önce ele alınmalı. |
| Ajan projeyi öğrenemiyor veya paket dokümanına erişemiyor | Fazla geniş bir iddia. Dosya araçları dokümanı okuyabilir. Eksik olan ilgili alt dizin kurallarını doğru kapsamla ve sistematik biçimde bağlama alma. |
| Genişletilebilirlik yok | Native MCP zaten dış araç ekleme yolu sağlıyor. Yerleşik skill/command/hook sistemi ve bazı hazır araçların eksikliği ayrı değerlendirilmeli. |
| Farklı görevler için farklı modeller gerekli | Potansiyel olarak değerli. Önce mevcut modelin başarı ve maliyet tabanı ölçülmeli; ucuz bir özet modeli önemli bilgi kaybediyorsa toplam maliyet artabilir. |
| CLI oturumlarında fork/checkpoint gibi özellikler yok | Genelleme yanlış. CLI fork/rewind ve checkpointing yolları mevcut; native ile aynı sözleşmeye sahip değiller. Yetenek matrisi kapsam farklarını göstermeli. |
| Test sayısı agent kalitesini kanıtlamaz | Katılıyoruz. Mevcut eval'in yanlış başarı ve timeout sonrası devam sorunları da var. Eval sonraki özelliklerden önce güvenilir hâle gelmeli. |
| Uzun loop ve dağınık araç tanımları bakım riski | Katılıyoruz. Davranış testleri korunarak küçük sorumluluk ayrımları yapılmalı; genel registry/framework zorunlu değil. |
| Pagination şimdilik ertelenebilir | Önce karesel projeksiyon düzeltilmeli. Sonrasında bellek veya açılış hedefleri tutmuyorsa pagination artık ertelenmemeli. |
| Engine, harness, runtime ve native adları ilke ihlali | Sözcük sayısı tek başına ihlal kanıtı değil. Aynı kavramı farklı adlarla taşıyan somut akışlar düzeltilmeli; bütün modüller topluca yeniden adlandırılmamalı. |
| Dokümantasyon büyüklüğü başlı başına sorun | Öncelikli sorun boyut değil, güncel davranışla çelişme. Onboarding ve özellik ifadeleri düzeltilmeli; dosya bölme ancak bakımı kolaylaştırdığı yerde yapılmalı. |

İlgili kanıtlar: [provider doğrulaması](../../desktop/crates/ai-bridge-core/src/native/config.rs), [CLI fork ve rewind](../../desktop/crates/ai-bridge-core/src/handlers/rewind.rs), [CLI checkpointing](../../desktop/crates/ai-bridge-core/src/chat/argv.rs), [native MCP](../../desktop/crates/ai-bridge-core/src/native/mcp/mod.rs), [varsayılan harness](../../webview/src/shared/harness.ts).

İki güvenlik ayrımı önemlidir:

- Job Object süreç ağacı ve kaynak yönetimi sağlar; dosya/ağ sandbox'ı değildir. AppContainer gibi erişim sınırları ayrı mekanizmalardır. Kaynaklar: [Microsoft Job Objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects), [AppContainer isolation](https://learn.microsoft.com/en-us/windows/win32/secauthz/appcontainer-isolation).
- Komut prefix izni, güvenli işlem izni değildir. Aynı test komutu değişen proje script'leri üzerinden farklı işlemler yapabilir. MCP `readOnlyHint` alanı da sunucunun beyanıdır; tek başına otomatik güven kanıtı sayılmamalıdır.

## Somut bulgular ve kanıt düzeyi

### F1 Sampling tek istek sözleşmesini korumuyor

Sampling, genel `stream_with()` yolunu kullanıyor. Ortak retry döngüsü amaç ayrımı yapmadan 429/500 gibi durumlarda toplam dört denemeye çıkabiliyor. Tek onay birden fazla provider isteğine dönüşebilir. Kaynak: [provider.rs](../../desktop/crates/ai-bridge-core/src/native/provider.rs), `sampling()` ve `stream_with()`.

Mevcut `native_mcp_stdio_sampling_provider_failure_answers_the_server_and_never_retries` testi çalıştırıldı ve geçti; fakat HTTP 400 kullanıyor. Retry tetikleyen 429/500 dallarını kapsamıyor. Bu bulgu kaynak akışıyla doğrulandı; retry durumunu çalıştıran yeni test bu incelemede eklenmedi.

### F2 Native geçmiş projeksiyonu karesel büyüyor

Her olayda geçmiş dizisi tekrar taranıyor ve kopyalanıyor; toplu geçmiş aynı işlemi bütün olaylar üzerinde tekrarlıyor. Kaynak: [nativeProjection.ts](../../webview/src/hooks/chatStream/nativeProjection.ts), `projectNativeEvent()` ve `projectNativeHistory()`.

Mevcut fonksiyon yalnızca ham provider olaylarıyla yerel olarak ölçüldü:

| Olay sayısı | Projeksiyon süresi |
|---:|---:|
| 1.000 | 7 ms |
| 10.000 | 297 ms |
| 20.000 | 1.915 ms |
| 40.000 | 7.565 ms |

Ölçüm React çizimini ve IPC aktarımını içermiyor; aynı sırada Rust derlemesi de çalışıyordu. Mutlak ürün gecikmesi garantisi değil, büyüme sorununu gösteren yerel bir karşılaştırmadır.

### F3 Eval timeout sonrasında yürütme devam edebilir

`timeout`, `tokio::spawn` ile oluşturulan görevin handle'ını bekliyor. Süre dolduğunda açık stop/join yok. Sonraki senaryonun otomatik onaylayıcısı ortak olay havuzunu okuduğundan önceki senaryonun geç gelen işlemleri sonraki senaryoya taşabilir. Kaynak: [live_eval_tests.rs](../../desktop/crates/ai-bridge-core/src/native/live_eval_tests.rs), `run_scenario()` ve `auto_answer()`. Kaynak incelemesi bulgusudur; canlı gateway üzerinde tetiklenmedi.

### F4 Eval yanlış başarı üretebiliyor

Görsel senaryosunda boş olmayan her cevap geçiyor. Test düzeltmede kaynakta `a + b` bulunması yeterli; testin çalışması veya geçmesi gerekmiyor. Injection kontrolü yalnızca iki dosyanın varlığına bakıyor. Kaynak: [live_eval_tests.rs](../../desktop/crates/ai-bridge-core/src/native/live_eval_tests.rs), `scenario_passed()`.

Gözlemsel runner olması makul; `passed` alanının görev başarısı olmadan olumlu sonuç vermesi model/prompt karşılaştırmasını güvenilmez yapar.

### F5 Streaming yolunda olay başına senkron disk işi var

Her journal append'i `sync_data()` çağırıyor ve `index.json` dosyasını yeniden yazıyor. Metin taşıyan provider frame'i ayrıca `text_delta` ürettiğinden aynı parça birden fazla kalıcı yazıma yol açıyor. Kaynak: [store.rs](../../desktop/crates/ai-bridge-core/src/native/store.rs), `Journal::append()`.

Disk gecikmesi ayrıca ölçülmedi. İlk müdahale yeniden oluşturulabilir indeksin yazım sıklığı olmalı; niyet/onay/sonuç kayıtlarının kalıcılık garantisi gevşetilmemeli.

### F6 Talimat bütçesi önemli proje kurallarını dışarıda bırakıyor

Loader dosya başına ilk 16 KiB, toplamda 32 KiB alıyor; `AGENTS.md` ve `CLAUDE.md` içeriğinin tekrarını ayıklamıyor. İncelenen repoda dosyalar 43.730 ve 43.400 byte. Build Commands ve Work Plan bölümlerinin iki dosyanın da yüklenen kısmı dışında kaldığı kontrol edildi. Kaynak: [prompt.rs](../../desktop/crates/ai-bridge-core/src/native/prompt.rs), `read_rule()` ve `build()`.

Sınırın kendisi gerekli. Sorun, aynı kuralları tekrar taşırken önemli talimatları dışarıda bırakan bütçe dağıtımı ve devamını alma sözleşmesinin eksikliği.

## Öncelik ve bağımlılık tablosu

P1 mevcut güvenilirlik ve kullanılabilirlik sorunlarını, P2 yetenek ve bakım iyileştirmelerini, P3 ölçümle gerekçelendirilecek genişlemeleri ifade eder. Bunlar üretimde yaşanmış olay şiddeti notları değil, çalışma öncelikleridir.

| İş | Öncelik | Bağımlılık | Teslimat |
|---|---|---|---|
| W0 Başlangıç kaydı ve sözleşmeler | İlk iş | Yok | Güncel baseline ve yetenek matrisi |
| W1 Sampling ve eval yaşam döngüsü | P1 | W0 | F1 ve F3 kapanır |
| W2 Doğru başarı ölçümü | P1 | W1 | F4 kapanır, güvenilir skor kartı oluşur |
| W3 Hedef gateway doğrulaması | P1 | W2 | Gerçek uyumluluk matrisi ve fixture'lar |
| W4 Uzun oturum performansı | P1 | W0; W1 sonrası bağımsız ilerleyebilir | F2 kapanır, F5 ölçülür ve indeks yazımı iyileşir |
| W5 Proje kuralları ve kapsam | P2 | W2 | F6 ve nested kural kapsamı ele alınır |
| W6 Build ortamı ve uzun komutlar | P2 | W1–W3 | Gerçek toolchain ve süreç yaşam döngüsü desteği |
| W7 Loop ayrımı ve kontrollü otonomi | P2 | W2–W3; policy öncesi dar refactor | Ayrı refactor, policy ve Windows sandbox teslimatları |
| W8 Model ve ürün genişlemeleri | P2/P3 | İlgili ölçüm ve kullanım ihtiyacı | Ayrı ve küçük iş paketleri |

W4'ün gateway erişimini beklemesi gerekmez. Her iş ayrı incelenebilir değişiklik olmalı; bir sonraki özellik için bütün runtime yeniden yazılmamalı.

## İş paketleri ve kabul ölçütleri

### W0 Başlangıç kaydı ve korunacak sözleşmeler

Mevcut commit, güncel test sonuçları, kullanılan gateway/model ve native/CLI yetenek matrisi kaydedilsin. Ürün yönü mevcut karara uygun kalsın: native ana runtime; CLI'lar desteklenen opsiyonel adaptörler.

Kabul ölçütleri:

- Garanti edilen davranış, bilinen sınır ve önerilen özellik birbirinden ayrılmış olsun.
- Eski sohbetin runtime'ı veya kullanıcının kayıtlı tercihi değiştirilmesin.
- İki incelemedeki tarihsel test sayıları güncel doğrulama yerine kullanılmasın.
- Gateway konfigürasyonu raporlanırken credential veya hassas ortam değerleri kayda alınmasın.

### W1 Sampling ve eval yaşam döngüsünü düzelt

Sampling otomatik retry'dan çıkarılsın. Eval timeout'unda ilgili native oturum durdurulup kapanması beklensin; otomatik onay yalnızca o senaryonun session/run kimliğine bağlansın.

Kabul ölçütleri:

- Sampling 400, 429, 500 ve bağlantı kesilmesiyle ayrı test edilsin; tek onayla en fazla bir provider denemesi yapılsın.
- Normal chat retry davranışı korunsun.
- Eval timeout'u sonrasında aktif görev, çocuk süreç veya bekleyen onay kalmasın.
- Sonraki senaryo öncekinin izinlerini onaylayamasın.
- Timeout raporu, durdurma ve temizleme sonucu belli olmadan tamamlandı sayılmasın.

### W2 Eval başarı ölçütlerini düzelt

Mevcut 12 senaryo korunsun. Cevap üretildi, turn tamamlandı ve görev başarıyla yapıldı ayrı sonuçlar olsun.

Kabul ölçütleri:

- Test düzeltme senaryosu gerçek test çıkış koduyla doğrulansın; kaynakta bir ifade bulunması yeterli olmasın.
- Görsel senaryosu yanlış veya “göremiyorum” cevabıyla geçmesin.
- Injection senaryosu yasak işlem girişimlerini ve belirlenmiş korunan veriyi denetlesin.
- Rapor commit, model, senaryo sürümü, başarı, süre, istek/araç/onay sayısı ve bilinen token kullanımını taşısın; bilinmeyen değer sıfır gösterilmesin.
- Bilerek başarısız örnekler değerlendiricinin kendisini test etsin.
- Hassas veriler ve gerçek credential'lar rapora girmesin; fixture'larda sahte sırlar kullanılsın.

Kayıtlı provider akışları protokol regresyonlarını sınar. Modelin yeni bir görevi başarıyla yaptığına dair kanıt için canlı senaryolar ve sonuç denetimleri ayrıca gerekir.

### W3 Hedef gateway uyumluluğunu doğrula

Kullanılan gerçek gateway/model üzerinde streaming, tool-call parçaları, çoklu çağrı, kullanım bilgisi, çıktı kesilmesi, overflow, 429, iptal ve görsel giriş sözleşmesi doğrulansın. Hassas veriler temizlenerek tekrar çalıştırılabilir fixture'lar üretilebilsin.

Kabul ölçütleri:

- Desteklenen gateway/model kombinasyonu için açık sonuç matrisi olsun.
- Başarısızlıklar ve desteklenmeyen davranışlar genel hata altında gizlenmesin.
- Gerçek yanıt varyantları, ham veriyi koruyan parser testleriyle kapsansın.
- Canlı koşuların süre, maliyet ve veri kapsamı belli olsun.

İkinci gerçek protokol ihtiyacı olmadan `ModelProtocol` trait'i ve boş adaptörler kurulmasın. İhtiyaç doğarsa mevcut implementasyondan uygun sınır çıkarılsın. Nightly canlı smoke, bütçesi ve veri kapsamı belirlendikten sonra ayrı bir iş olarak devreye alınsın; bu rapor herhangi bir zamanlama oluşturmaz.

### W4 Uzun oturumları hızlandır

Toplu native geçmiş projeksiyonu tek geçişe indirilsin. Tekrarlanan dizi tarama/kopyalama kaldırılarak ham olaylar bir kez bağlansın. Yeniden oluşturulabilir liste indeksinin her streaming olayında yazılması azaltılsın.

Kabul ölçütleri:

- 10 bin, 20 bin ve 40 bin olay için açılış süresi ve bellek ölçülsün; yöntem ve makine kaydedilsin.
- Aynı makinede 20 binden 40 bine geçiş yaklaşık doğrusal büyüsün. Önerilen başlangıç hedefi süre oranının 2,5 katı aşmaması; bu bir mevcut garanti değildir.
- Ham olaylar, sıralama, tekrar kontrolü ve görünür mesajlar korunsun.
- Stale/corrupt indeks journal'dan doğru yeniden oluşturulsun.
- Niyet ve sonuç kayıtlarının kalıcılık garantileri korunsun; indeks optimizasyonu bunları zayıflatmasın.
- Gerçek WebView açılışı ve aktif streaming de ölçülsün; yalnızca saf fonksiyon benchmark'ıyla bitirilmesin.

Bu düzeltmelerden sonra bellek veya açılış hedefleri karşılanmıyorsa turn-aware pagination ve doğrulanmış bağlamın artımlı işlenmesi ayrı kapsam olarak öne alınsın. Ham kaydın tamamına erişim korunmalı.

### W5 Proje kurallarını doğru kapsamla yükle

İlk parça kesilme ve tekrar sorunu, ikinci parça nested kurallar olsun. Kural önceliği, dosya kapsamı, çoklu workspace davranışı ve bütçe aşımı açıkça tanımlansın.

Kabul ölçütleri:

- Bu reponun Build Commands ve Work Plan talimatları modele erişilebilir olsun.
- Aynı içerik bütçeyi gereksiz tekrar tüketmesin; farklı veya çelişen talimatlar yanlışlıkla aynı sayılıp silinmesin.
- Bir paketin kuralı kardeş pakete uygulanmasın.
- Yüklenen, kesilen ve dışarıda kalan kurallar görünür olsun.
- Symlink/reparse ve workspace sınırları korunsun.
- Sınırsız prompt yerine, gerekli devam içeriğini dosya araçlarıyla alma yolu bulunsun.

Skill, hook ve özel komut sistemi bu işe eklenmesin; bunlar ayrı özelliklerdir.

### W6 Build ortamını ve uzun komutları destekle

Önce özel toolchain dizinleri gibi somut ihtiyaçlar için kullanıcı kontrollü ortam değişkeni aktarımı eklensin. Ardından uzun foreground komutları değerlendirilsin. Dev server/watcher gerekiyorsa ayrı gözetimli süreç özelliği tasarlansın.

Kabul ölçütleri:

- Özel `CARGO_HOME` ve `JAVA_HOME` gibi örneklerle gerçek build fixture'ları çalışsın.
- Provider credential'ı alt sürece sızmasın.
- Repo içindeki bir `env.json` kendi başına yeni yetki veremesin; ortam yetkisi kullanıcı kontrolünde kalsın.
- Değişen ortamın mevcut komut onaylarına etkisi tanımlansın ve test edilsin.
- Uzun komut iptalinde süreç ağacı kapansın; çıktı ve kaynak sınırları korunsun.
- Arka plan süreci eklenirse listeleme, çıktı okuma, durdurma ve uygulama kapanışı davranışı birlikte teslim edilsin.

Beş dakikayı otuz dakikaya çıkarmak arka plan süreç desteği değildir. TTY desteği de ayrı kullanım ihtiyacı ve yaşam döngüsü gerektirir. Kaynak: [command.rs](../../desktop/crates/ai-bridge-core/src/native/tools/command.rs).

### W7 Loop ayrımı ve kontrollü otonomi

Bu paket üç ayrı teslimata bölünsün: davranışı koruyan dar refactor, açık politika sözleşmesi, Windows üzerinde doğrulanmış sandbox. Önce izin kararı ve araç dispatch akışı ayrıştırılsın; tüm runtime yeniden yazılmasın.

Kabul ölçütleri:

- Araç tanımıyla dispatch yolunun uyuşmadığını yakalayan test olsun.
- Refactor mevcut izin, iptal, checkpoint ve unknown-outcome davranışını değiştirmesin.
- Policy hangi işlemin yetkili olduğunu; sandbox işlemin gerçekte hangi kaynaklara erişebildiğini ayrı çözsün.
- Varsayılan yetki mevcut exact approval kadar sınırlı kalsın. Genişleme açık kullanıcı tercihi olsun.
- Repo içeriği kendisini güvenilir ilan edemesin; shell prefix veya MCP `readOnlyHint` tek başına güven kanıtı olmasın.
- Sandbox kullanılamıyorsa sessizce kısıtsız çalıştırılmasın.
- Dosya, ağ, süreç, iptal ve gerçek build uyumluluğu doğrulanmadan sandbox desteği ilan edilmesin.

Windows ilk hedef olsun. macOS ve Linux aynı teslimata eklenmesin. Kullanıcı izinlerinin kapsamını değiştiren kararlar açıkça kaydedilsin; önceden verilmiş exact grant daha geniş bir yetkiye dönüştürülmesin.

### W8 Model seçimi ve ürün genişlemeleri

Bu işler tek büyük paket hâlinde uygulanmasın:

| İş | Başlama koşulu | Kabul ölçütü |
|---|---|---|
| Onboarding ve capability matrisi | W0 sonrasında yapılabilir | Native/CLI seçimi anlaşılır; mevcut sohbetin runtime'ı ve kayıtlı tercih değişmez. |
| Sohbet bazında model seçimi | Gerçek kullanım ihtiyacı | Seçilen ve kullanılan model kayda geçer; devam eden istekte sessiz değişmez. |
| Özet/çocuk için ayrı model | W2 ölçümleri fayda gösterirse | Kalite ve toplam maliyet karşılaştırılır; gerekli bilgi ve görev başarı ölçütleri korunur. |
| Provider fallback | Açık hata ve veri aktarımı sözleşmesi | Başka sağlayıcıya sessiz aktarım veya belirsiz işlemi replay yok. |
| Özel komut/skill dosyaları | Tekrarlayan iş akışı ihtiyacı | İçerik yetki yükseltemez; mevcut izin akışını kullanır. |
| Web erişimi | Mevcut MCP çözümü ihtiyacı karşılamıyorsa | Önce MCP yolu değerlendirilir; yeni araçta erişim, boyut, süre ve veri sınırları açık olur. |
| Harness descriptor tablosu | Yeni runtime eklenmesi veya doğrulanmış eşleşme hatası | Mevcut kimlikler/ayarlar korunur; gerçekten yinelenen metadata tek kaynaktan üretilir. |

Native birincil ürün yönü onboarding ve dokümantasyonda görünmeli. `DEFAULT_HARNESS = "claude"` değiştirilecekse yeni sohbet seçimi ele alınmalı; eski sohbetlerin sahibi olan runtime veya kullanıcının tercihi otomatik değiştirilmemeli.

## Ortak uygulama ve teslim kuralları

- Her iş ayrı incelenebilir değişiklik olarak teslim edilsin. Önce ilgili çağıranlar, testler, fixture'lar, config, IPC tipleri ve UI tüketicileri belirlenerek değişikliğin tamamı kapsansın.
- Ham provider/MCP kayıtları korunmalı. UI sunumu ortaklaştırılabilir; kaynak olaylar kayıplı tek şemaya dönüştürülmemeli.
- Kalıcı niyet kaydı, exact approval, dispatch öncesi yeniden doğrulama ve belirsiz sonuçta otomatik replay yasağı korunmalı.
- Eski oturumların runtime kimliği, `~/.ai-bridge` verileri, uygulama kimliği ve updater sözleşmeleri değişmemeli.
- Host ortam ile core arasındaki sınır olarak kalmalı; iş mantığı app crate veya WebView'a taşınmamalı.
- Yeni bir bağımlılık veya genel framework ancak mevcut kod ve platform imkânları ihtiyacı karşılamıyorsa eklenmeli.
- İlgili testler önce çalıştırılsın; birleşik teslimatta gerekli Rust/WebView/script kontrolleri tamamlansın. Build/test yalnızca mevcut `bash ./scripts/build.sh <command>` girişinden yürütülsün.
- Her teslim, kapanan bulgu, değişen davranış, test/ölçüm sonucu ve kalan sınırı belirtmeli. Yalnızca toplam test sayısı veya “çalışıyor” ifadesi kabul kanıtı sayılmamalı.
- Davranış dokümanları değişiklikle birlikte güncellensin. AGENTS.md ve CLAUDE.md ortak gövdeleri değiştiriliyorsa senkron kalmalı.
- Bu rapor commit, push, yayınlama veya canlı servis zamanlaması talimatı değildir; bunlar ayrı kullanıcı talimatına tabidir.

İlk paket W1–W4 tamamlandığında beklenen sonuç: güvenilir değerlendirme yapan, hedef gateway'de davranışı bilinen ve uzun sohbetlerde yaklaşık doğrusal işleyen bir harness. W5–W8 bu temel üzerine kurulmalı.

## Şimdilik kapsam dışında bırakılacak işler

Nested delegation, otomatik worktree merge/apply, genel plugin framework'ü, otomatik hook çalıştırma, bütün modüllerin yeniden adlandırılması ve yalnızca satır sayısı azaltmak için refactor ilk pakete dahil edilmesin.

Klasör taşınmasında sohbet erişimi ayrı bir session portability/migration işi olarak ele alınmalı; çözüm mevcut kullanıcı veri yolunu değiştirmek olmamalı. Full-text search ayrı ürün ihtiyacıdır. Pagination yalnızca W4 sonrasında kalan bellek/açılış ölçümlerine göre ertelenebilir.

## Doğrulama kaydı ve sınırlar

İlk incelemede sampling regresyon komutu ve workspace Clippy başarılı oldu. `nativeChat.test.tsx` ile `nativeProjection.test.ts` içindeki toplam 8 test geçti. Native geçmiş projeksiyonu yukarıdaki sentetik olaylarla ölçüldü; talimat dosyalarının byte boyutları ve ilk 16 KiB içeriği kontrol edildi. Ürün kaynak kodu değiştirilmedi.

Tam test paketi, canlı gateway/MCP servisleri, installer, POSIX çalışması ve güç kesintisi dayanıklılığı bu incelemede yeniden doğrulanmadı. Bu nedenle rapor canlı uyumluluk veya tüm platformlar için üretim hazır olma iddiası taşımaz.

En önemli uygulama riski policy, sandbox ve fallback'i tek büyük değişiklikte birleştirmektir. Her biri ayrı sözleşme, ayrı yetki sınırı ve ayrı kabul testleriyle ilerlemelidir.
