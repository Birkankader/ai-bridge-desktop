# AI Bridge — Kullanılabilirlik ve performans iyileştirme raporu

**İlk inceleme:** 23 Ekim 2026  
**Gerçek IDE/JCEF ölçüm güncellemesi:** 23–24 Ekim 2026  
**Arayüz/açılış maddelerinin uygulanması:** 24 Ekim 2026 ([bölüm](#arayüz-açılış-ve-kaynak-maddelerinin-uygulanması--24-ekim-2026))  
**İncelenen temel:** `e568d22` ve inceleme anındaki kaydedilmemiş çalışma ağacı değişiklikleri.  
**Kapsam:** React WebView, Node.js backend, Kotlin/JCEF entegrasyonu, mevcut dağıtım çıktıları ve önceki performans incelemeleri.

**Ana değerlendirme:** Eklentinin özellik kapsamı güçlü. En büyük iyileştirme fırsatı; kullanıcının işlemlere güvenmesini sağlamak, uzun sohbetlerde yapılan işi azaltmak ve yalnız kullanılan ekranları/süreçleri hazır tutmak. İlk yatırımın yeni tema veya yeni özelliklerden önce bu alanlara gitmesini öneriyorum.

İlk inceleme bölümleri kaynak koduna dayanır; o aşamada canlı IDE üzerinde görsel kullanılabilirlik testi, CPU profili veya RAM karşılaştırması yapılmadı. Kodda görülen davranışlar ile bunların tahmini performans etkileri aşağıda ayrılmıştır. Bu bölümlerdeki başarı ölçütleri önerilen kabul koşullarıdır. Sonraki uygulama ve ölçüm bölümleri ise yapılan değişiklikleri ve elde edilen sonuçları ayrıca kaydeder; ilk incelemenin sınır notları tarihsel bağlamıyla korunmuştur.

## Eklentinin işleyişi

AI Bridge, Agent CLI kullanımını JetBrains içinde sohbet, bağlam seçimi, izin yönetimi, görev kuyruğu ve değişiklik incelemesiyle bir araya getiriyor. React arayüzü WebSocket üzerinden Node.js backend ile konuşuyor. Oturumlar, CLI süreçleri, dosya işlemleri ve görev yürütme Node.js tarafında; editör/diff gibi IDE yetenekleri Kotlin adaptöründe. Aynı WebView ve Node.js backend tarayıcı dağıtımında da kullanılıyor.

Kullanıcı açısından temel akış: **projeyi/bağlamı seç → isteği gönder → gerekirse izin ver → ilerlemeyi izle → değişikliği incele → devam et.** Kuyruk, arka plan görevleri, zamanlanmış mesajlar, otomatik devam, hesap/model/izin ayarları bu akışın çevresinde yer alıyor. İyileştirmelerin amacı bu özellikleri kaldırmak değil, gerekli anda anlaşılır hale getirmek olmalı.

Mimari korunmalı: iş mantığı Kotlin'e taşınmamalı; özgün CLI kayıtlarının alanları backend'de değiştirilmemeli veya performans gerekçesiyle düşürülmemeli. Görüntüleme amaçlı indeksleme ve filtreleme WebView'da, kayıpsız taşıma ve süreç yönetimi Node.js'te kalmalı.

## Korunması gereken mevcut iyi çözümler

- Düşük kaynak modu, görünürlük takibi, uzak mesajlarda çizim/yeniden işleme azaltımı ve akış deltalarının animation frame içinde birleştirilmesi mevcut.
- Mesaj/aksiyon context'leri ayrılmış; değişmeyen mesajlar için memoization ve araç sonucu birleştirme önbelleği bulunuyor.
- Geçmiş sayfalaması, dört oturumluk backend önbelleği, CLI görev limiti ve sınırlı görev kuyruğu var.
- Kaynak paneli yalnız görünürken örnekleme istiyor. MCP yönetim panelinin gereksiz ön yüklemesi kaldırılmış.
- Windows başlangıcında kaynak çıkarma paylaşımı, Node keşfinin arka planda yapılması, CLI ön ısıtma temizliği ve süreç sahipliği için çalışmalar yapılmış.
- JCEF sekme taşıma sırasında tekrar kullanılıyor; kapanmış sekmeler için temizlik var. İlk çizim yükleme katmanı ve başlangıç aşaması günlükleri mevcut.
- Kuyruk düzenleme, API yeniden deneme açıklamaları, izin modu açıklamaları, taslak koruma ve dar panel uyarlamaları zaten bulunuyor.

Dolayısıyla “memo ekleyin”, “sayfalama yapın”, “kaynak paneli ekleyin”, “tüm polling'i kaldırın” gibi genel öneriler mevcut durumu doğru tarif etmez. Aşağıdaki öneriler bu temellerin açık bıraktığı alanlara yöneliktir.

## Öncelik özeti

**P1:** İlk iyileştirme turu. **P2:** İkinci tur veya ölçüm sonrasında.  
**Efor:** Küçük = dar kapsamlı değişiklik; Orta = birkaç bileşen ve regresyon doğrulaması; Büyük = durum/lifecycle/protokol değişikliği. Takvim tahmini değildir.

| Sıra | İyileştirme | Öncelik | Efor | Kullanıcıya beklenen fayda |
|---|---|---|---|---|
| 1 | Onay kısayollarını gerçek odağa bağlama | P1 | Küçük | İstemeden izin verme riskini kaldırma |
| 2 | Ayar taslağı ve kayıt sonucunu görünür kılma | P1 | Orta | Yazılan değerin ve kaydın güvenilir olması |
| 3 | Kaybolan araç kartlarını ve yanlış sınıflanan akış hatalarını düzeltme | P1 | Orta | Ne yapıldığının eksiksiz anlaşılması |
| 4 | Açılış/akış/kaynak ölçümünü tamamlama | P1 | Orta | Optimizasyonu gerçek darboğaza yöneltme |
| 5 | Route/dil yükünü ve toplu sekme restore'unu azaltma | P1 | Orta | Daha hızlı ilk kullanılabilir sohbet |
| 6 | Akış sırasında tüm geçmişin tekrar işlenmesini azaltma | P1 | Orta–Büyük | Uzun sohbette yazma/kaydırma akıcılığı |
| 7 | Geçmiş önbelleğine bayt bütçesi ve ortak yükleme ekleme | P1 | Orta | Büyük oturumlarda daha kontrollü RAM |
| 8 | Yavaş WebSocket alıcısı için kayıpsız tampon politikası | P1 | Büyük | Yoğun çıktıda belleğin kontrol altında kalması |
| 9 | Ortak dialog davranışı ve görünür arka plan iş durumu | P1/P2 | Orta | Tutarlı klavye kullanımı ve anlaşılır durdurma |
| 10 | İnaktif CLI/JCEF bütçesi, uzun sohbet DOM'u ve log akışı | P2 | Büyük | Çok sekmede ve uzun kullanımda daha düşük kaynak tüketimi |

## 1. UI: Görsel düzen ve tutarlılık

### 1.1 Açılır pencereler için ortak bir temel kullanın — P1, Orta

**Kod bulgusu:** [SettingsOverlay][K01] Escape ve dışarı tıklamayı yönetiyor; ancak dialog semantiği, erişilebilir başlık, odak kapanı ve açan düğmeye odak dönüşü burada uygulanmıyor. Diğer pencerelerde farklı elle yazılmış odak yönetimleri bulunuyor. Bu, bütün pencerelerin erişilemez olduğu anlamına gelmez; davranış birliği eksiktir.

**Öneri:** Ortak Dialog/Popover bileşenleri oluşturun. İlk geçişi ayarlar ve MCP penceresinde yapın. Pencere başlığı, kapatma düğmesi, kaydırma alanı, yüklenme ve hata alanı tutarlı olsun. Tab/Shift+Tab aktif modal içinde dolaşmalı, Escape yalnız üstteki katmanı kapatmalı ve kapanınca odak başlangıç kontrolüne dönmeli. Bunlar [W3C modal dialog modelinin](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/) temel davranışlarıdır.

**Kütüphane adayı:** Mevcut renkleri ve tasarımı koruyabilen Radix Dialog/Popover gibi başsız bileşenler bu ihtiyaca uygundur. Radix odak yönetimi, klavye ve ARIA davranışlarını sağlar; uygulamanın kendi global kısayollarını ayrıca düzeltmek gerekir. [Radix erişilebilirlik belgesi](https://www.radix-ui.com/primitives/docs/overview/accessibility).

**Kabul ölçütü:** İç içe pencere, klavyeyle açma/kapatma, ekran okuyucu ve dar JCEF panelinde aynı davranış; arkadaki sohbetin yanlışlıkla tetiklenmemesi.

### 1.2 Okunabilirlik ve tıklama hedeflerini ayırın — P2, Küçük–Orta

**Kod bulgusu:** [Ortak stillerde][K02] 11–13 px metinler, 28 px mesaj kontrolleri ve 18×10 px mesaj gezinme hedefleri var. Tema token'ları ve zoom desteği mevcut. Bu ölçüler tek başına erişilebilirlik ihlali kanıtı değildir; özellikle küçük hedefler ve dar panelde okunabilirlik test adayıdır.

**Öneri:** Kompakt görünümü koruyup “Rahat” yoğunluk seçeneği sunun. İkon küçük kalabilir; etkileşim alanı büyüyebilir. Sohbet metni, ikincil bilgi ve hata metni için tutarlı tipografi kullanın. Ana gönder/durdur/onay eylemleri metinle de anlaşılmalı. Renk farkına ek olarak durum adı ve ikon kullanın. Yeni bir ikon veya animasyon paketi bu aşamada gerekli değil.

**Kabul ölçütü:** 320/420/800 px panel genişliği, açık/koyu tema ve farklı ölçeklerde ana kontrollerin taşmaması; klavye odağının görünmesi; yoğunluk değişirken okunmakta olan mesaj konumunun korunması. Kontrast ayrıca ölçülmeli; kaynak incelemesinden “yetersiz kontrast” sonucu çıkarılmadı.

## 2. UX: Karışıklığı azaltma ve kolay kullanım

### 2.1 Onay kısayollarını düzeltin — P1, Küçük

**Kod bulgusu:** [useApprovalKeyboard][K03] pencere düzeyinde Enter'ı yakalayıp `focusedIndex` seçeneğini çalıştırıyor. [Metin alanı kontrolü][K04] input/textarea/contenteditable öğelerini dışarıda bırakıyor; düğmeleri dışlamıyor. Onay başlığındaki [diff açma düğmesi][K05] de bu kapsama giriyor.

**Kullanıcı etkisi:** Kullanıcı Tab ile dosya adına veya panel küçültme düğmesine gidip Enter bastığında, doğal düğme davranışı yerine seçili izin eylemi tetiklenebilir. Bu, kaynakta izlenebilen bir risk; canlı UI senaryosunda henüz denenmedi.

**Öneri:** Enter gerçek odaklı düğmeyi çalıştırsın. Sayısal ve yön tuşu kısayolları yalnız panelin açıkça sahip olduğu odakta devreye girsin. Uygulama genelinde kısayol önceliği tek bir kurala bağlansın.

**Kabul ölçütü:** Diff açma, küçültme ve vazgeç düğmelerinde Enter yalnız ilgili kontrolü çalıştırmalı; dosya inceleme eylemi hiçbir izin RPC'si üretmemeli.

### 2.2 Ayar alanlarında yerel taslak ve görünür kayıt durumu kullanın — P1, Orta

**Kod bulgusu:** [Yanıt dili alanı][K06] her tuşta backend'e kayıt gönderiyor. Alan kapsam ayarından okunurken [iyimser güncelleme][K07] birleşik önbelleğe uygulanıyor. Başarısızlıkta rollback ve log var; ilgili alan hatayı kullanıcıya açıklamıyor.

**Kullanıcı etkisi:** Gecikmede yazı eski değere dönebilir; kullanıcı ayarın gerçekten kaydedilip kaydedilmediğini anlayamaz. Bu yolun bütün ayarlarda aynı olduğunu varsaymıyorum; ortak kayıt yaklaşımı ilgili kontrollerden başlayarak yaygınlaştırılmalı.

**Öneri:** Metni yerel taslakta anında gösterin. Kısa debounce veya odaktan çıkışta kayıt yapın; son değişikliğin önceki yanıtlarla ezilmesini engelleyin. Satırda “Kaydediliyor”, “Kaydedildi” veya “Kaydedilemedi — Tekrar dene” gösterin. “Bu proje / Tüm projeler” kapsamı ve değişikliğin ne zaman etkili olacağı görünür olsun.

**Kabul ölçütü:** 500 ms yapay gecikmede hızlı yazma kaybolmamalı. Başarısız kayıt taslağı silmemeli. Ayarlar kapatılırken bekleyen değişikliğin sonucu belirli olmalı.

### 2.3 İlk kullanım ve ayar bulma akışını güçlendirin — P2, Orta

**Kod bulgusu:** [Boş sohbet][K08] marka ve iki ipucu sunuyor; başlangıç eylemi yok. Ayarlar üç ana gruba sadeleştirilmiş; bazı seçenekler kapalı ayrıntı bölümlerinde. Bu sadeleştirme korunmalı.

**Öneri:** En fazla üç başlangıç eylemi sunun: “Projeyi açıkla”, “Seçili kodu incele”, “Bir değişiklik planla”. Eylem, gönderilmeden düzenlenebilen bir taslak oluştursun. Mevcut görev şablonlarından yararlanın. Aktif proje ve izin modunun anlamını bir satırda hatırlatın; mevcut mod açıklamalarını yeniden yazılmış ikinci bir sistemle çoğaltmayın.

Ayarlar içinde “RAM”, “izin”, “otomatik devam”, “diff”, “Enter” gibi kullanıcı kelimelerini anlayan küçük bir arama ekleyin. Sonuç ilgili kapalı bölümü açıp ayarı vurgulasın ve kapsamını göstersin. Bu boyutta arama için büyük bir arama kütüphanesi gerekli değil.

**Kabul ölçütü:** Yeni kullanıcı ilk anlamlı taslağı kısa sürede hazırlayabilmeli ve hangi projede, hangi izin modunda çalıştığını açıklayabilmeli. Örneğin 30 saniyelik hedef kullanıcı testiyle sınanabilir; bugün sağlandığı iddia edilmiyor.

## 3. Kaynak yönetimi: RAM ve CPU

### 3.1 Çalışan görev sayısı ile sıcak tutulan süreç sayısını ayırın — P2, Büyük

**Kod bulgusu:** [Görev limiti][K09] canlı CLI sayısını sınırlamıyor. İş bitince görev slotu serbest kalabiliyor fakat CLI süreçleri açık sekmeler için yaşamaya devam ediyor. [JCEF havuzu][K10] da açık-inaktif sekmelerde browser/DOM durumunu koruyor. Kapanış temizliği mevcut; bu bir bellek sızıntısı tespiti değildir.

**Öneri:** İki ayrı bütçe kullanın: eşzamanlı çalışan işler ve sıcak tutulan boşta CLI'ler. Ölçüm sonrasında JCEF için ayrıca pasif sekme bütçesi değerlendirin. Uzun süredir kullanılmayan, gerçekten boşta ve güvenle devam ettirilebilen oturumları uyutun; son kullanılan birkaç oturumu sıcak tutun.

Çalışan arka plan görevi, izin bekleyişi, recovery veya kaydedilmemiş durum uyutmaya engel olmalı. Taslak, seçim, scroll ve diff düzenlemeleri güvenle korunmadan browser serbest bırakılmamalı. Browser uyutulması backend'in abone sayısı ve CLI temizliğiyle birlikte tasarlanmalı; sekme taşıma/split davranışı bozulmamalı.

**Kabul ölçütü:** 1/5/20 sekmede birer tur sonrası 15–30 dakika bekleyişte süreç sayısı ve RAM karşılaştırılmalı. RAM kazanımı ile yeniden açma gecikmesi birlikte raporlanmalı; kullanıcı durumu kaybolmamalı.

### 3.2 Geçmiş önbelleğine bayt bütçesi ve ortak yükleme ekleyin — P1, Orta

**Kod bulgusu:** [Geçmiş önbelleği][K11] dört oturumla sınırlı. Bir oturumun ana ve alt ajan kayıtları büyük olabiliyor. Aynı önbellek boşluğunda başlayan eşzamanlı istekler için ortak bekleyen yükleme kaydı yok. Dosyayı akışla okumak, sonuçtaki tüm kayıt nesnelerinin heap'te tutulmasını ortadan kaldırmıyor.

**Öneri:** Oturum sayısına ek olarak tahmini bayt/entry bütçeli LRU kullanın. Aynı oturum ve dosya sürümü için tek okuma/ayrıştırma işi paylaşın. Önbellekten çıkarma yalnız RAM kopyasını etkilemeli; özgün JSONL verisi ve alanları korunmalı. Daha ileri aşamada append tabanlı indeks ve dosya offset'leriyle sayfa yükleme değerlendirilebilir.

Alt ajan dosyalarının geçerlilik kontrolü de güçlendirilmeli: [mevcut kontrol][K12] ana dosya ve alt ajan dizininin zamanına dayanıyor. Var olan bir alt ajan dosyasına eklenen verinin eski önbellekte kalmaması için dosya bazlı fingerprint veya invalidation kullanılmalı.

**Kabul ölçütü:** Büyük bir oturumu iki görünüm aynı anda açtığında tek ayrıştırma yapılmalı. Dört büyük oturum için heap belirlenen bütçede kalmalı; alt ajan dosyasına yeni kayıt eklenince geçmiş güncellenmeli.

### 3.3 WebSocket ve canlı log aktarımını alıcının hızına göre yönetin — P1/P2, Büyük

**Kod bulgusu:** [WebSocket gönderim yollarında][K13] `ws.send` öncesi bağlantı bazlı bayt bütçesi veya `bufferedAmount` kontrolü görünmüyor. Yavaş bağlantıda tampon büyümesi riski var; bunun gerçek büyüklüğü ölçülmedi.

**Öneri:** Bağlantı başına tampon bütçesi, sıra numarası ve kayıpsız yeniden eşitleme tasarlayın. CLI olaylarını atarak çözmeyin. Gerekirse özgün olayları değiştirmeyen taşıma zarfları, disk destekli tekrar oynatma veya kontrollü yeniden bağlantı kullanın. Geçici izin/kuyruk durumları da geri kurulmalı; yalnız kayıt dosyasını tekrar okumak her durum için yeterli olmayabilir.

**Ek fırsat:** [Arka plan çıktı izleyicisi][K14] 200 ms debounce uyguluyor ancak her güncellemede tam metin snapshot'ı gönderiyor. [Okuyucu][K15] zaten boyut sınırı uygulasa da aynı metnin tekrar okunup iletilmesi maliyetli olabilir. Dosya başına ortak watcher, başlangıç snapshot'ı ve ardından offset tabanlı eklemeler kullanın. Truncate/rotate için açık reset olayı üretin.

**Kabul ölçütü:** Yavaş istemci ve yoğun araç çıktısında backend RSS'i bütçede kalmalı; hızlı istemciler etkilenmemeli. Log aktarımı dosyanın gerçek büyümesine yakın olmalı. Yeniden bağlanma, UTF-8 sınırları ve dosya rotasyonunda kayıp/tekrar olmamalı.

## 4. Açılış hızı

### 4.1 İlk yükü route ve dil sınırlarında küçültün — P1, Orta

**Kod bulgusu:** [App][K16] ayarlar, oturum paneli ve diff sayfasını statik import ediyor. [i18n kurulumu][K17] bütün katalogları `eager: true` ile yüklüyor. İncelenen kaynakta **9 dil, 99 JSON dosyası, toplam 768.907 bayt** çeviri dosyası var.

Diskteki mevcut üretim çıktısında ana JavaScript **2.678.931 bayt**, ana CSS **270.553 bayt**. Bunlar sıkıştırılmamış dosya boyutlarıdır; güncel kaynak yeniden derlenmediğinden mevcut çalışma ağacının kesin bundle ölçümü değildir. Bütün JS boyutunun çeviriden veya Shiki'den geldiği sonucu çıkarılamaz.

**Öneri:** Mevcut lazy yüklemeyi ayar/oturum paneli gibi route'lara genişletin. İlk görünüm için seçili dil ve İngilizce fallback'in gerekli namespace'lerini yükleyin; kalanları ihtiyaç anında alın. Dil çözülene kadar kısa ve doğru yerelleştirilmiş yükleme görünümü sağlayın. React'in [lazy/Suspense desteği](https://react.dev/reference/react/lazy) ve i18next'in [sonradan kaynak yükleme desteği](https://www.i18next.com/how-to/add-or-load-translations) bu yaklaşımı karşılıyor; yeni bir framework gerekmiyor.

Kod bölme zaten var: örneğin diff yüzeyi ayrı yükleniyor. [Vite yapılandırmasında][K18] `inlineDynamicImports: false`; eski “tek bundle” açıklamaları güncel değerle uyuşmuyor. JCEF'nin bütün parçalı yüklemeleri yapamadığını varsaymak yerine gerçek paket yolunu test edin.

**Kabul ölçütü:** İlk sohbet açılışında kullanılmayan ayar kodu ve diğer diller yüklenmemeli. Üretim JCEF ve tarayıcıda çevrimdışı yerel chunk yükleme, dil değiştirme ve chunk hata kurtarması çalışmalı. İlk kullanılabilir mesaj alanı p50/p95 süresi düşmeli.

### 4.2 Restore sırasında yalnız aktif sekmeyi açın — P1, Orta

**Kod bulgusu:** [ToolWindowHost.hydrate][K19] kayıtlı sekmelerin hepsi için `openOrFocus` çağırıyor. Bu fonksiyon içerik ekleyip sekmeyi seçiyor ve tool window'u aktive ediyor. Her geçici seçimin gerçek browser maliyeti doğurup doğurmadığı IDE üzerinde ölçülmeli.

**Öneri:** Önce sekme başlıklarını geri yükleyin; kayıtlı aktif sekmeyi yalnız bir kez seçin. Diğer panelleri ilk gerçek seçime kadar oluşturmayın. Bu öneri sidebar restore yoluna yöneliktir; editor sekmelerinin platform tarafından geri yüklenmesi ayrı korunmalı.

**Kabul ölçütü:** 1/5/20 kayıtlı sekmede açılışta oluşturulan JCEF sayısı ve aktif sohbetin kullanılabilirlik süresi ölçülmeli. Kullanıcı odağı sıçramamalı. JCEF oluşturmayı SDK kurallarını incelemeden rastgele arka threade taşımak önerilmiyor.

## 5. Kullanım akıcılığı

### 5.1 Her akış güncellemesinde geçmişin tamamını işlemekten kaçının — P1, Orta–Büyük

**Kod bulgusu:** [useChatStream][K20] deltaları animation frame'de birleştiriyor; fakat güncellemede tüm mesaj dizisini `map` ile dolaşıyor. Sonrasında [ChatPage][K21], [araç sonucu birleştirme][K22] ve [bölümleme][K23] yolları tekrar çalışıyor. Önceki memo/nesne tekrar kullanım optimizasyonları var; bunlar tüm dizi taramalarını ortadan kaldırmıyor.

**Öneri:** Tamamlanmış geçmiş ile değişen son mesajın sunum durumunu ayırın. Mesaj/araç kimliği bazlı indeksler ve yalnız etkilenen bölümün yeniden hesaplanmasını kullanın. Özgün mesaj nesnelerinin alanlarını koruyun; türetilmiş indeks UI'ya ait olsun. İlk aşamada yeni state kütüphanesi eklemek yerine mevcut React yapısındaki güncelleme sınırlarını daraltın.

**Kabul ölçütü:** Aynı akış kaydı 100/1.000/10.000 girişle tekrar oynatıldığında delta başına süre ve React commit maliyeti ölçülmeli. Yazma ve kaydırma gecikmesi geçmiş büyüdükçe keskin biçimde artmamalı; araç sonuçları doğru mesajda kalmalı.

### 5.2 Görünmeyen içeriğin çizim tasarrufunu RAM tasarrufuyla tamamlayın — P2, Büyük

**Kod bulgusu:** [MessageViewport][K24] DOM ve bileşen durumunu bilerek tutuyor; `content-visibility` ve snapshot ile işi azaltıyor. [Daraltılmış yanıtlar][K25] da mounted kalıyor. [Gizli yanıt sayısı][K26] render sonrası DOM'dan sayılıyor. Bu, seçim ve kaydırma doğruluğunu korumak için yapılmış bilinçli bir tercih; basitçe “sanallaştırma yok” diye değerlendirilmemeli.

**Öneri:** Önce sayfa/section bazında sınırlı bir sunum penceresi prototipi yapın. Daraltılmış tamamlanmış bölümlerin sayısını veriye bağlı bir sunum özetinden üretin; sırf sayaç için tüm ağır alt ağacı çalıştırmayın. Seçili metin, açık araç kartı, mesaj aramasına atlama, sticky başlık ve geçmiş yüklemede scroll anchor korunmalı.

Gerekirse [TanStack Virtual](https://tanstack.com/virtual/latest/docs/introduction) görünür pencere ve dinamik boyutlandırma için adaydır. Kütüphaneyi eklemek bu davranışları kendiliğinden çözmez; mevcut seçim/scroll düzeltmeleri geri alınmamalı.

**Kabul ölçütü:** Uzun sohbet boyunca yüklenen sayfa sayısı arttığında mounted DOM belirli bütçede kalmalı. Metin seçimi, kopyalama, arama, geri yükleme ve açık kart durumu kaybolmamalı. Kazanç ölçülmezse mevcut yaklaşım korunmalı.

### 5.3 Kod renklendirme ve DOM taramalarını ana etkileşimden uzaklaştırın — P2, Orta

**Kod bulgusu:** [Shiki entegrasyonu][K27] tek highlighter ve ihtiyaç anında dil yükleme kullanıyor; bunlar iyi. Yüklenmiş dilin tokenization işlemi ise senkron. [Kod bloğu kontrolleri][K28] içerik değiştikçe observer'ı yeniden kuruyor ve alt ağacı tarıyor.

**Öneri:** Uzun kod bloklarını worker'da renklendirin veya akış sırasında sade/seyrek güncellenen görünüm, blok tamamlanınca tam renklendirme uygulayın. Eski bir worker sonucu yeni içeriği ezmemeli. CodeBlockWrapControls için kalıcı observer, yalnız eklenen başlıkları işleme ve frame başına birleştirme değerlendirin. Görünmeyen tamamlanmış bloklarda gereksiz taramayı durdurun.

[Shiki'nin resmi performans rehberi](https://shiki.style/guide/best-performance) worker ve küçük modül sınırlarını öneriyor. Ancak projenin Chromium 104 hedefi nedeniyle JavaScript regex motoruna körlemesine geçilmemeli; desteklenen JCEF sürümlerinde motor/worker uyumluluğu doğrulanmalı. Bütün dil dosyalarının başlangıçta parse edildiği iddia edilmiyor; mevcut kod dilleri zaten talep üzerine yüklüyor.

**Kabul ölçütü:** Büyük kod bloğu akarken yazma ve durdurma eylemi yanıt vermeli; renklendirme tamamlandığında içerik veya seçim sıçramamalı. Önce/sonra main-thread uzun görevleri karşılaştırılmalı.

## 6. Yapılanların kullanıcıya net aktarılması

### 6.1 Tek bir görev durumu ve açık durdurma kapsamı sunun — P1/P2, Orta

**Kod bulgusu:** Bağlantı, kuyruk, API retry, izin ve streaming bilgileri ayrı bileşenlerde. [Bağlantı banner'ı][K29] yeniden bağlanma metni gösteriyor; geçen süre veya doğrudan çözüm eylemi yok. API retry bileşeninde ise deneme/geri sayım bilgisi zaten mevcut. [Üç nokta menüsü][K30] arka plan görevlerini listeliyor ama ana başlıkta çalışan iş sayısı görünmüyor. [Durdurma akışında][K31] bütün arka plan işlerini durdurma ek Escape hareketlerine bağlı bir yol da içeriyor.

**Öneri:** Kullanıcının baktığı sabit bir alanda mevcut gerçek durumu özetleyin. Birden fazla banner eklemek yerine önem sırasına göre tek ana durum ve açılabilir ayrıntı kullanın. Çalışan iş varsa “2 arka plan işi” metinli bir kontrol gösterin; mevcut görev panelini açsın. “Bu yanıtı durdur” ve “Tüm işleri durdur” kapsamları görünür olsun.

| Durum | Örnek kullanıcı metni | Uygun eylem |
|---|---|---|
| İstek henüz kabul edilmedi | “Mesaj gönderiliyor” | Gerekirse iptal |
| Backend kuyruğu | “Sırada — 2 işin bitmesi bekleniyor” | Kuyruktan çıkar |
| Araç çalışıyor | “Test komutu çalışıyor” | Çıktıyı aç / durdur |
| İzin gerekli | “Dosya değişikliği için onayın bekleniyor” | İncele / izin ver / reddet |
| Sağlayıcı geri denemesi | Mevcut gerçek geri sayımı göster | Beklemeyi durdur |
| Yerel bağlantı kesik | “Sohbet bağlantısı yeniden kuruluyor” | Tekrar bağlan / ayrıntı |
| Arka plan işi devam ediyor | “Yanıt durdu; 2 arka plan işi devam ediyor” | İşleri aç / tümünü durdur |
| Değişiklik uygulanmış | “3 dosya değiştirildi; inceleyebilirsin” | Değişiklikleri aç |

Metinler yalnız eldeki gerçek duruma dayanmalı. Bağlantı kesilmişse işin kesin durduğu veya güvenle devam ettiği söylenmemeli; “işin durumu doğrulanamıyor” gerektiğinde ayrı durum olmalı. Hızlı token değişimleri ekran okuyucuya sürekli okutulmamalı.

**Başlangıç dili:** [LoadingPhase][K32] ve [ilk HTML][K33] içinde sabit İngilizce metinler var. Türkçe kullanıcıya “Sohbet hazırlanıyor” gibi metin, ayrıntıda teknik aşama gösterilmeli. [Başlangıç hataları][K34] stderr ve geliştirme odaklı mesajları ana metne taşıyabiliyor. Birincil eylem hata türüne göre seçilmeli; teknik çıktı “Ayrıntılar” altında kopyalanabilmeli.

**Kabul ölçütü:** Kullanıcı “Şu anda ne yapılıyor, benden bir şey bekleniyor mu, durdurunca ne durur?” sorularını tek bakışta cevaplayabilmeli. Backend kopması, API retry, izin bekleme ve arka plan işi ayrı sınanmalı.

### 6.2 Görüntüleme ve işleme hatalarını sessizce kaybetmeyin — P1, Orta

**UI kanıtı:** [ToolRenderer][K35] hata sınırını fallback vermeden kullanıyor; [StreamSafeErrorBoundary][K36] hata halinde `null` döndürüyor. Araç kartı görünmez olabilir.

**Öneri:** Araç adı ve bilinen çalışma durumu korunsun. “Sonuç gösterilemedi”, “Ham sonucu göster/kopyala”, “Görünümü yeniden dene” sunulsun. Görüntüyü yeniden denemek aracı yeniden çalıştırmamalı; dosya yazma/komut yürütme gibi yan etkiler tekrarlanmamalı.

**Backend kanıtı:** [CLI çıktı işleyicisinde][K37] `JSON.parse` ve `handleStreamEvent` aynı catch içinde. Geçerli JSON'un işlenmesi hata verirse “Non-JSON CLI output” olarak sınıflanabiliyor. Ham olay aktarımı sonraki işleme adımlarına bağlı olduğu için UI'ya eksik bilgi ulaşması riski var.

**Öneri:** Ayrıştırma hatası ile olay işleme hatasını ayırın; yan etkileri izole edin. Geçerli özgün olayın tam bir kez aktarılması, terminal görev durumunun korunması ve tanı kimliğiyle açıklanabilir hata üretimi birlikte tasarlansın.

**Kabul ölçütü:** Hatalı renderer ve kontrollü backend yan-etki istisnasında işlem ekrandan kaybolmamalı. Ham olayın alanları korunmalı, geçerli JSON yanlış etiketlenmemeli ve yeniden deneme mükerrer araç yürütmesi üretmemeli.

### 6.3 Kaynak ve açılış ölçümünün neyi kapsadığını açıkça gösterin — P1, Orta

**Kod bulgusu:** [RuntimeResourceSampler][K38] Windows'ta CLI CPU/RAM ölçümünü açıkça kullanılamaz olarak döndürüyor. Backend'in kendi ölçümü mevcut. Bu nedenle kaynak paneli Windows'ta bütün eklenti maliyetini göstermiyor. JCEF ve JVM maliyeti de yalnız Node verisinden çıkarılamaz.

**Öneri:** Mevcut Windows native helper altyapısına, görünür kaynak paneli istediğinde süreç ağacı CPU zamanı ve bellek örneklemesi ekleyin. “Backend”, “CLI süreç ağacı” ve ölçülemeyen “IDE/JCEF” kapsamlarını ayırın; bilinmeyen değer sıfır olmasın. Bütün IDE maliyetini doğrudan eklentiye atfetmeyin.

**Açılış:** [Mevcut ilk çizim sinyali][K39] yararlı fakat kullanıcının geçmişi görebildiği ve mesaj gönderebildiği anla aynı değil. Var olan aşama günlüklerine tek başlangıç kimliğiyle şu kilometre taşlarını ekleyin: panel açıldı, backend hazır, WebSocket doğrulandı, geçmiş göründü, mesaj alanı yazılabilir, gönderim kullanılabilir, ilk yanıt geldi. Sağlayıcı bekleme süresini yerel UI/CLI hazırlığından ayırın.

**Kabul ölçütü:** Aynı süreç kümesi ve aynı bellek tanımıyla Windows ölçümü karşılaştırılmalı. Panel kapalıyken ek örnekleme olmamalı. Kullanıcıya gösterilen “hazır” durumu gerçek kullanılabilirlikle örtüşmeli.

## Kütüphane kararı

| Aday | Karar | Gerekçe ve koşul |
|---|---|---|
| Radix Dialog/Popover | Hedefli pilot önerilir | Ortak odak/klavye/modal davranışı için. Tüm UI kitini taşımadan, mevcut tema korunarak. [Resmi kaynak](https://www.radix-ui.com/primitives/docs/overview/introduction) |
| TanStack Virtual | Profilleme ve prototipten sonra | Uzun sohbet DOM bütçesi için. Değişken yükseklik, seçim, prepend ve arama regresyonları çözülmeden yaygınlaştırılmamalı. [Resmi kaynak](https://tanstack.com/virtual/latest/docs/introduction) |
| React lazy/Suspense | Mevcut bağımlılıkla kullanın | Route bazında ilk yükü azaltmak için. [Resmi kaynak](https://react.dev/reference/react/lazy) |
| i18next kaynak yükleme | Mevcut altyapıyı genişletin | Dil/namespace yükleme için yeni bir çeviri sistemi gerekmez. [Resmi kaynak](https://www.i18next.com/how-to/add-or-load-translations) |
| Shiki + Web Worker | Mevcut kütüphaneyi optimize edin | Büyük bloklarda ana thread maliyetini ayırmak için. Hedef JCEF uyumluluğu doğrulanmalı. [Resmi kaynak](https://shiki.style/guide/best-performance) |
| Yeni state/animasyon/ikon/diff paketi | Şimdilik eklemeyin | React Query, Streamdown/Shiki, toast, ikon ve diff çözümleri zaten var; ölçülmüş bir açık olmadan paket sayısı artmamalı. |

Her aday için gerçek production bundle farkı, lisans, React 18 ve hedef JCEF uyumluluğu uygulama aşamasında kontrol edilmeli. “Erişilebilir kütüphane kullanıldı” uygulamanın global kısayollarının otomatik düzeldiği anlamına gelmez.

## Önerilen uygulama sırası

1. **Güvenilir etkileşim:** Onay klavyesi, ayar taslağı/kayıt durumu ve araç kartı fallback'i. Akış hata sınıflandırmasını düzeltin; ilk ortak dialog pilotunu ve görünür arka plan iş durumunu bu turda uygulayın. Bunların faydası performans yüzdesine bağlı değil.
2. **Ölçüm ve ilk açılış:** Windows süreç kapsamı, uçtan uca başlangıç ölçümü; route/dil yükleme ve yalnız aktif sekmenin restore edilmesi. Önce/sonra aynı fixture ve makineyle karşılaştırın.
3. **Uzun kullanım:** Akışta artımlı işleme, bayt bütçeli geçmiş önbelleği ve yavaş WebSocket alıcısı politikası. Büyük sohbet ve çoklu görünüm senaryolarını birlikte sınayın.
4. **Kaynak bütçesi ve UI tutarlılığı:** Boşta CLI/JCEF politikası, DOM penceresi prototipi, worker, ortak dialog deseninin kalan pencerelere yayılması, ilk kullanım ve ayar araması.

**İkinci tur adayları:** Recovery beklerken görev slotunu tutan yol, bağımsız sağlayıcıdaki işleri gereksiz bekletebilir. Oturum sırası ile çalıştırma izni ayrılabilir; ortak hesap/sağlayıcı kotasında yeni deneme fırtınası yaratılmamalı. OSR yedek repaint timer'ı görünmezken durdurulabilir; mevcut görüntü bozulması düzeltmesi ölçmeden kaldırılmamalı. Ayrı tanı loglarının rotasyon/buffer bütçesi iyileştirilebilir; özgün CLI iş olaylarıyla tanı logları karıştırılmamalı.

## Başarı nasıl ölçülmeli?

| Senaryo | Ölçülecek veri | Beklenen doğrulama |
|---|---|---|
| Soğuk/sıcak açılış; yeni/geçmiş sohbet | İlk çizim, yazılabilir alan, gönderime hazır olma p50/p95 | Kazancın hangi aşamada olduğu belli |
| 1/5/20 sekme | JVM, JCEF, Node, CLI süreç sayısı ve bellek; uyandırma süresi | Bellek bütçesi ile geri dönüş hızı dengeli |
| 100/1.000/10.000 girişlik sohbet | UI commit, uzun main-thread görevleri, DOM sayısı, heap | Akış ve kaydırma geçmiş büyüdükçe bozulmuyor |
| Büyük kod/diff/araç çıktısı | Yazma ve stop gecikmesi; tokenization/parse süresi | Ağır çıktı ana kontrolleri kilitlemiyor |
| Yavaş WebSocket + hızlı ikinci görünüm | Gönderim tamponu, RSS, olay gecikmesi, sıra tutarlılığı | Tek yavaş görünüm diğerlerini sürüklemiyor |
| 500 ms ayar kaydı ve başarısız yazma | Son taslak/değer, hata görünürlüğü | Kayıp yazı ve belirsiz kayıt yok |
| İzin, arka plan işi, bağlantı kopması | Kullanıcının durumu ve sonraki eylemi anlama başarısı | Yanlış onay ve yanlış durdurma beklentisi yok |
| Tekrarlı aç/kapat/yeniden bağlan | Dinleyici, watcher, timer, socket ve süreç sayısı | Kaynaklar tekrar kullanımda birikmiyor |

İlk turda yerel tanı yeterli: Node event-loop gecikmesi, cache hit/miss ve tahmini baytları, socket tamponları, CLI boşta kalma süreleri ve UI performans işaretleri. Yeni bir uzak telemetri servisi bu raporun gereği değil. Sabit yüzde hızlanma veya RAM tasarrufu ancak aynı ortamda önce/sonra ölçümüyle verilmeli.

## İnceleme sınırları ve doğrulama notları

- Çalışma ağacındaki mevcut değişiklikler esas alındı; uygulama kodu değiştirilmedi. Yalnız bu rapor oluşturuldu.
- Depo yönergesinde belirtilen `ignore/plan.md` bu kopyada bulunamadı.
- `bash ./scripts/build.sh -h` çalıştırıldı; bu ortamda CRLF satır sonu nedeniyle `pipefail\r: invalid option name` hatası verdi. Build script'i değiştirilmedi; derleme ve test paketi çalıştırılmadı. Bu hata uygulamanın çalışmadığı anlamına gelmez.
- Mevcut `dist` boyutları dosya gözlemidir; yeni build veya çalışma zamanı profili değildir.
- UI önerileri bileşen/CSS incelemesine dayanır. Kullanıcının açık IDE ekranı incelenmedi; renk, kontrast, gerçek yerleşim ve kullanıcı davranışı hakkında doğrulanmamış görsel sonuç iddia edilmedi.
- Önceki performans belgelerindeki geçmiş test/benchmark sonuçları bu incelemenin yeni doğrulaması olarak kullanılmadı.

## Uygulama ve ölçüm sonucu — 23 Ekim 2026

Bu bölüm ilk incelemeden sonraki performans çalışmasını kaydeder. Yukarıdaki “uygulama kodu değiştirilmedi / test çalıştırılmadı” notları yalnız ilk raporun hazırlandığı anı anlatır.

### Uygulanan değişiklikler

- **Akış:** Ölçümde en büyük maliyet, her metin parçasında geçmiş araç sonuçlarını yeniden birleştirmekti. Tek bağımsız assistant metni değiştiğinde mevcut araç ekleri ve değişmeyen satır nesneleri korunuyor. Araç girdisi/sonucu, progress, kimlik veya bağlantı değişimi, sayfalama ve çoklu değişiklikler tam birleştirme yolunu kullanıyor. Özgün CLI alanları korunuyor; önbellek yalnız son nesli tutuyor.
- **Açılış:** Ayarlar ekranı açıldığında yükleniyor. Yükleme/hata/yeniden deneme durumu aynı panel içinde gösteriliyor; sohbet ve taslak korunuyor. İlk JavaScript yükü net 61.755 byte (%2,289), gzip ölçümünde 14.064 byte azaldı. Bu fark eşzamanlı tanılama ve akış değişikliklerini de içeriyor; yalnız route ayrımının izole ölçümü değil.
- **Kaynak ölçümü:** Windows native helper, istenen CLI köklerinin bağlı canlı süreç ağaçlarından çalışma kümesi ve CPU sayaçlarını okuyor. Eksik ölçüm sıfır gösterilmiyor; CPU ilk örnekte boş, ikinci örnekten sonra hesaplanıyor. PID yeniden kullanımında CPU geçmişi sıfırlanıyor. Mevcut bir saniyelik önbellek ve eşzamanlı istek birleştirme korunuyor; yeni sürekli tarayıcı/timer eklenmedi.
- **Yerel tanılama:** `?diagnostics=performance` ile modül, WebSocket, yazılabilir alan, gönderim ve geçmiş kilometre taşları `window.__aiBridgePerformance.snapshot()` üzerinden okunabiliyor. Normal kullanımda gözlemci kurulmaz; uzun görev geçmişi 128 kayıtla sınırlı. Gönderime hazır olmak CLI veya sağlayıcının yanıt vermeye hazır olduğunu belirtmez. BFCache ve sayfa kapanışı temizliği test edildi.

Yeni ürün bağımlılığı eklenmedi. Benchmark tarayıcısı, geliştirme ortamındaki Playwright ve kurulu Edge'i kullanıyor.

### Önce / sonra

| Ölçüm | Önce | Sonra | Sonuç |
|---|---:|---:|---|
| 100 giriş, akış veri hazırlığı | 0,0375 ms/kare | 0,0112 ms/kare | %70,1 azalma |
| 1.000 giriş, akış veri hazırlığı | 0,3295 ms/kare | 0,0711 ms/kare | %78,4 azalma |
| 10.000 giriş, akış veri hazırlığı | 2,5457 ms/kare | 0,6414 ms/kare | %74,8 azalma |
| İlk JavaScript, sıkıştırılmamış | 2.697.928 byte | 2.636.173 byte | %2,289 azalma |
| Yeni tarayıcı bağlamı, yazılabilir alan p50 / p95 | 2309,3 / 2732,8 ms | 2316,6 / 2728,1 ms | Belirgin hızlanma yok |
| Önbellekli yenileme, yazılabilir alan p50 / p95 | 48,2 / 51,5 ms | 48,4 / 52,0 ms | Belirgin hızlanma yok |
| Windows CLI CPU/RAM | Ölçülemiyordu | 8/8 RAM, 7/8 CPU örneği | İlk CPU örneğinin boş olması beklenir |

Akış ölçümü, her boyutta 40 güncelleme × 5 örneğin medyanıdır; bir ısınma örneği dışarıda bırakıldı. Yalnız veri dönüşümlerini kapsar; React commit, çizim, kaydırma, ağ veya model yanıt süresi ölçümü değildir. 10.000 girişte birleştirme maliyeti 1,9402 → 0,0192 ms/kare oldu. Geçmiş içerik okumaları kalktı; O(N) referans kontrolü ve çıktı dizisi kopyası sürüyor. Kuyruk geçmişinden her çağrıda yeni nesne üreten dönüşümler hızlı yolun devreye girmesini engelleyebilir.

Açılış karşılaştırması aynı makinede, yerel sabit ACK sunucusu ve paketlenmiş WebView ile 10 yeni bağlam + 10 önbellekli yenileme içerir. Yeni bağlam tarayıcı önbelleğini temizler; işletim sistemi önbelleğini veya tarayıcı sürecini soğuk başlatmaz. Sonradan alınan **iki ayrı tanı örneğinde** 2210–2227 ms, HTML isteği başlamadan önce geçti; HTML tamamlandıktan 96–103 ms sonra yazı alanı kullanılabildi. Bu sonuç ortam/tarayıcı kaynaklı başlangıç beklemesini uygulama çalıştırma maliyetinden ayırır; beklemenin kesin nedeni belirlenmedi. İki tanı örneği önce/sonra istatistiğine katılmadı. Üretim ayarlar parçasının yüklenmesi ve gerçek `send-ready` işaretleri de tarayıcıda doğrulandı; sayfa hatası oluşmadı.

Windows kaynak fixture'ı 24 MiB parent + 32 MiB child ve düzenli CPU yükü içerdi. Örnek alma gecikmesi p50 **34,60 ms**, p95 **42,46 ms**; 16 eşzamanlı çağrı 8 taramada birleşti. Ölçülen ağaç, iki Node sürecine ek olarak bağlı `conhost` sürecini içerdiği için yalnız Node öz-bildirim toplamından daha büyüktü. Bu sonuç **RAM tasarrufu veya eski örnekleyiciye göre hızlanma iddiası değildir**. Native helper tanıtılmadan önce Windows yolu ölçüm yapmıyordu. Benchmark kapanışında eski PID'ye tekrar sonlandırma sinyali gönderilmesi kaldırıldı; normal ve zorlanan parent kapanışında child'ın çıktığı ayrıca doğrulandı.

### Doğrulama ve tekrar çalıştırma

- **126 odaklı WebView regresyon testi**, **34 backend testi**, **28 native test** geçti. Ayrıca üç akış benchmark senaryosu, tarayıcı yükleme kontrolleri ve iki benchmark cleanup smoke'u geçti.
- `wv-build`, `wv-lint`, `be-build`, `be-lint` başarılı. Son WebView build'i TypeScript kontrolünü de içerdi. Tam IDE/JCEF çalıştırması ve plugin dağıtım build'i bu turda yapılmadı.
- Yeni ölçüm komutları: `bash ./scripts/build.sh wv-bench-stream`, `bash ./scripts/build.sh wv-bench-startup docs/performance/startup-browser-local.json 10`, `bash ./scripts/build.sh be-bench-runtime --native`.
- Tarayıcı benchmark'ı önce `wv-build` ister; Playwright paket dizini `PLAYWRIGHT_MODULE_DIR`, Chromium kanalı `BENCH_BROWSER_CHANNEL` ile seçilebilir. Varsayılan kanal `msedge`. Kaynak benchmark'ı Windows Node ve `be-build` ile üretilmiş native helper ister; çıktısı `ignore/benchmarks/` altına gider.
- Bu makinede CRLF nedeniyle komutlar WSL üzerinden Git Bash'e yönlendirildi: `bash -c '"/mnt/c/Program Files/Git/bin/bash.exe" -o igncr ./scripts/build.sh <komut>'`.

Ham sonuçlar: [akış önce](performance/stream-baseline.json), [akış sonra](performance/stream-after.json), [bundle önce](performance/startup-bundle-before.json), [bundle sonra](performance/startup-bundle-after.json), [tarayıcı önce](performance/startup-browser-before.json), [tarayıcı sonra](performance/startup-browser-after.json), [ayrı açılış tanısı](performance/startup-browser-diagnostic.json), [Windows önce](performance/runtime-resources-baseline.json), [Windows sonra](performance/runtime-resources-native.json).

### Kalan sınırlar ve sıradaki ölçüm

Canlı IDE/JVM/JCEF belleği, gerçek backend/CLI başlangıcı, sağlayıcı gecikmesi ve geçmiş yüklü sohbetin uçtan uca açılışı bu turda ölçülmedi. V8 heap, toplam süreç RAM'i değildir; anlamlı bellek düşüşü doğrulanmadı. Windows toplamı canlı PPID bağları üzerinden bulunabilen ağaçtır; kapanmış ara süreç üzerinden kopan işler dahil olmayabilir ve değer tüm Job Object kullanımı olarak yorumlanmamalıdır.

Sıradaki ölçüm, aynı geçmiş sohbetle gerçek JCEF açılış aşamalarını ve uzun sohbetin React/çizim maliyetini ayırmalı. Ardından geçmiş önbelleğine bayt bütçesi ve yavaş WebSocket alıcısı politikasına geçilmeli. Bu turdaki mikrobenchmark kazancı, bu iki alanın çözüldüğü anlamına gelmez.

## Gerçek Windows IDE/JCEF ölçümü — 23–24 Ekim 2026

**Tamamlanan çalışma:** Gerçek JCEF'de CPU/akıcılık, host seçimi, güncel plugin paketinin panel açılışı ve ayrı IDE süreçlerinde RAM ölçümleri alındı. Akış ve kaydırmada CPU azalması doğrulandı; RAM tasarrufu doğrulanmadı. Aşağıdaki sonuçlar, önceki bölümde belirtilen canlı JCEF ölçümü eksikliğinin uzun sohbet ve sayfa bağlantısı kısmını giderir.

### Ortam ve ölçümün kapsamı

Ölçümler Windows üzerinde IntelliJ IDEA 2026.2.2'nin gerçek, görünür JCEF panelinde yapıldı. Panel boyutu 850 × 878 piksel, işlemci Intel Core i7-14700KF idi. Test IDE'si ayrı config, system, plugins, log, home ve proje dizinleriyle başlatıldı; kullanıcının açık IDE'si veya ayarları kullanılmadı. Kısa sandbox yolu, uzun Windows yollarında karşılaşılan JBR başlangıç engelini önlemek içindir; ürünün açılış kazancı olarak sayılmadı.

Uzun sohbet senaryosunda üretim WebView çıktısı ve gerçek JCEF kullanıldı; geçmiş ile akış verisi yerel sentetik WebSocket sunucusundan sağlandı. **Bu senaryoda Agent CLI veya sağlayıcı çağrısı yapılmadı.** Ayarlar `lowResourceMode=true`, `chatPagination=false` idi. Bu nedenle 10.000 girişli yük tüm geçmişi birlikte zorlar; varsayılan sayfalamanın açık olduğu kullanımı temsil etmez. 100, 1.000 ve 10.000 özgün giriş eksiksiz teslim edildi. Araç sonuçları ilgili mesajla birleştirildiği için karşılık gelen DOM mesaj sayıları 80, 800 ve 8.000 oldu. Akış 100 delta ve iki yeni satır, kaydırma 16 hareket içerdi. Böylece model/ağ gecikmesinden bağımsız arayüz maliyeti karşılaştırıldı; gerçek sağlayıcıyla uçtan uca görev süresi ölçülmedi.

Native örnekleyici, IDE kök PID'sini ve süreç oluşturulma kimliklerini sabitleyerek JVM, JCEF, backend ve gözlenebilen diğer alt süreçlerin kümülatif CPU sayaçlarını okudu. CDP ölçümleri ana renderer'ın JavaScript/çizim işini gösterir. Yerel fixture sunucusu ve örnekleyici IDE ağacının dışındadır; toplam IDE CPU değerine dahil değildir. CPU için %100 bir mantıksal çekirdeğin tamamını ifade eder. Aynı işi daha kısa sürede bitiren bir fazın ortalama CPU yüzdesi artabileceğinden, aşağıda iş başına **CPU-saniyesi** karşılaştırılır.

### Darboğaza göre uygulanan değişiklikler

- **Yerel bağlantı:** Kotlin'in oluşturduğu WebView URL'si, backend'in IPv4 dinleyicisiyle aynı adresi kullanacak şekilde `localhost` yerine `127.0.0.1` oldu. Yeni/kayıtlı oturum URL'leri, çalışma dizini, eşleştirme parametreleri ve tanılama bayrağı regresyon testleriyle korundu.
- **Kapalı gönderim menüsü:** `SendActionMenu` kapalıyken menü içeriğinin değişken sohbet durumuna abonelikleri kaldırıldı. Menü açıldığında güncel verilerle kuruluyor; kapalı menünün her akış parçasında çalışması önlendi.
- **Mesaj gezintisi:** `MessageNavigator`, kaydırmada tüm mesajları tekrar taramak yerine mesaj indeksini ve ikili aramayı kullanıyor. Mesaj listesi değiştiğinde indeks güncelleniyor.
- **Mesaj satırları:** `ChatMessageRow` memo sınırıyla, değişmeyen geçmiş satırlarının üst bileşendeki her güncellemede yeniden çalışması azaltıldı. Satır anahtarları, DOM yapısı ve mevcut seçim davranışı korundu; güncel debug işlemleri ayrıca ele alındı.

Bu dört değişiklik birlikte doğrulandı. Uzun sohbet tablosu son üç değişikliğin toplam etkisini gösterir; her bileşene ayrı bir yüzde atfedilmez. Yeni ürün kütüphanesi eklenmedi.

### Uzun sohbet: CPU ve akıcılık

10.000 girişli senaryo, her sürüm için **iki tekrarla** karşılaştırıldı; 100 ve 1.000 giriş için birer önce/sonra çifti alındı. Aşağıdaki CPU değerleri aynı fazın iki tekrardaki aritmetik ortalamasıdır; ilgili akış ve kaydırma fazlarında gözlenen süreçler için CPU sayaç kapsamı %100'dür.

| 10.000 giriş, n=2 | Önce | Sonra | Değişim |
|---|---:|---:|---:|
| Akış, tüm gözlenen IDE ağacı | 13,891 CPU-s | 8,172 CPU-s | %41,17 azalma |
| Akış, JCEF süreçleri | 13,336 CPU-s | 7,844 CPU-s | %41,18 azalma |
| Kaydırma, tüm gözlenen IDE ağacı | 46,570 CPU-s | 3,938 CPU-s | %91,55 azalma |
| Kaydırma, JCEF süreçleri | 44,305 CPU-s | 3,578 CPU-s | %91,92 azalma |

| 10.000 girişte arayüz gözlemi | Önce | Sonra |
|---|---:|---:|
| Son akış işaretinin gözlenme gecikmesi, iki tekrarın medyanı | 4.772 ms | 728,5 ms |
| Akış sırasında kare aralığı p95, iki tekrardaki aralık | 3.400,0–3.899,9 ms | 100,0–133,4 ms |
| Kaydırmada kare aralığı p95, iki tekrardaki aralık | 2.400,0–2.699,9 ms | 66,6–66,7 ms |

Son akış işaretinin gecikmesi, sunucunun son delta gönderiminden işaretin DOM'da gözlenmesine kadar geçen süreyi ve polling + iki animation frame beklemesini içerir. Tek token'ın boyanma süresi veya klavye gecikmesi değildir. Kare tablosu, iki kaydın ayrı p95 değerlerinin aralığıdır; birleştirilmiş dağılımın p95'i değildir. Test ortamında temel RAF temposu yaklaşık 33,3 ms olduğundan 60 FPS sonucu çıkarılmaz. Akışta hâlâ 100 ms üzeri boşluklar/uzun işler görülüyor; büyük geçmişte takılma tamamen çözülmüş değildir.

**Geçmiş yükleme için hızlanma iddiası yok.** Tam kapsamlı ilk 10.000 giriş yükleme çiftinde CPU 8,625 → 9,859 CPU-s, 1.000 giriş çiftinde 1,406 → 1,453 CPU-s oldu. İkinci 10.000 giriş yüklemesinde süreç geçişleri nedeniyle CPU kapsamı yaklaşık %91; 100 giriş yüklemesindeki renderer geçişinde %0'dı. Bu eksik aralıklar sıfır maliyet olarak yorumlanmadı ve kazanç hesabına alınmadı. Çalışmanın ölçülmüş getirisi, geçmiş yüklendikten sonraki akış ve kaydırmadadır.

Ham kayıtlar: [önce 1](performance/jcef-clean-before-1.json), [sonra 1](performance/jcef-clean-after-1.json), [önce 2](performance/jcef-clean-before-2.json), [sonra 2](performance/jcef-clean-after-2.json). [Türetilmiş karşılaştırma](performance/jcef-comparison.json), CPU sayaçları ve süreç kimlikleri üzerinden yeniden hesaplandı; özetlerle uyuştu. Önceki deneme/profil kayıtları bu tablodaki iki tekrarın yerine kullanılmadı.

### Açılışta host karşılaştırması

İlk gerçek JCEF tanısı, `localhost` belge bağlantısında yaklaşık 310 ms bekleme gösterdi. Ardından aynı üretim dosyalarıyla, aynı açık JCEF içinde altı yeni yerel sunucu/port ve eşleştirme belirteci kullanıldı. Sıra `localhost → 127.0.0.1 → 127.0.0.1 → localhost → localhost → 127.0.0.1` idi. Her host için üç tekrarın medyanı aşağıdadır. Her deneme boş yeni sohbeti açtı; gönderime hazır işaretinden sonra iki animation frame beklendi, ardından fixture kapatıldı. Sonunda gerçek sandbox backend sayfasına dönüş doğrulandı.

| Açılış ölçümü, n=3/host | `localhost` | `127.0.0.1` |
|---|---:|---:|
| Modülün başlama işareti | 415,0 ms | 143,4 ms |
| Yazılabilir sohbet alanı | 438,7 ms | 171,5 ms |
| WebSocket açık | 763,5 ms | 194,1 ms |
| Gönderime hazır | 767,1 ms | 197,2 ms |
| Yazılabilir alandan WebSocket açılışına kadar | 328,1 ms | 22,6 ms |

Tablonun ilk dört satırı navigation başlangıcından itibaren ölçülür; son satır iki arayüz kilometre taşı arasındaki süredir. Bu kontrollü JCEF senaryosunda IPv4 adresi, gönderime hazır olma medyanını yaklaşık 570 ms azalttı. Bu değer **IDE sürecinin başlatılmasından itibaren toplam açılış süresi değildir**; tarayıcı navigasyonuyla başlar ve fixture backend'ine kadar uzanır. CLI/sağlayıcının hazır olduğunu da belirtmez.

DNS süresi iki hostta da 0 ms göründü; dolayısıyla bekleme “310 ms DNS çözümü” diye adlandırılmaz. `localhost` belge yanıtları yeni bağlantı ve yaklaşık 309 ms connect süresi gösterdi. IPv4 belge yanıtlarında ise CDP `connectionReused=true` bildirdi; Navigation Timing'deki 0 ms connect, yeni TCP bağlantısının sıfır maliyetli olduğu anlamına gelmez. Kayıtlar son uzak adresi `127.0.0.1` olarak gösterir, başarısız olası IPv6 denemesini göstermez. Sonuç host seçiminin bu JCEF ortamındaki etkisini destekler; IPv6 fallback mekanizmasını kesin olarak kanıtlamaz. Açık renderer, JIT ve işletim sistemi önbellekleri sıfırlanmadığı için soğuk IDE açılışıyla eşitlenmez.

Ham kanıt: [ilk gerçek JCEF tanısı](performance/jcef-initial.json), [altı denemelik host karşılaştırması](performance/jcef-startup-hosts.json).

### Güncel paketle gerçek panel açılışı

Host karşılaştırmasına ek olarak, önceki ve güncel plugin paketi ayrı IDE süreçlerinde açıldı. 24 Ekim 00:07:46 ve 00:11:27 kayıtları gerçek Node backend'ini kullanır; CLI metadata işlemleri yerel test CLI'sinden sağlanır, sağlayıcı isteği yapılmaz. Güncel sayfanın tanı verisi navigasyon/yenileme yapılmadan okundu. Bu karşılaştırma **sürüm başına tek açılıştır (n=1)**; aynı mevcut test profili ve sıcak işletim sistemi/IDE önbellekleri kullanıldı.

| Aşama | Önce | Güncel paket | Ölçüm başlangıcı |
|---|---:|---:|---|
| Backend portunun hazır olması | 155 ms | 157 ms | Backend başlatma isteği |
| JCEF edinimi | 25 ms | 24 ms | Browser ediniminin başlaması |
| Kotlin `page-load` | 529 ms | 288 ms | İlk sayfa yüklemesi öncesi kaplama saati |
| Kotlin `first-paint` bildirimi | 599 ms | 345 ms | Aynı kaplama saati |
| Yazılabilir sohbet alanı | 418,0 ms | 163,9 ms | WebView navigation başlangıcı |
| Gönderime hazır | 747,5 ms | 190,8 ms | WebView navigation başlangıcı |

Backend hazırlığında bu çiftte hızlanma görülmedi; azalma sayfanın yüklenmesi ve arayüzün hazır olmasındadır. Kotlin `first-paint` kaydı, React'in yükleme yer tutucusunu değiştirmesi ve iki animation frame sonrasında gelen uygulama bildirimidir; Chromium'un standart First Contentful Paint metriği değildir. Başlangıç saatleri farklıdır ve bazı aşamalar paraleldir; tablodaki değerler toplanarak toplam IDE açılış süresi elde edilmez. IDE güven ekranında geçen süre bu panel ölçümünün dışında kalır. Bu çift paketin gerçek JCEF'de çalıştığını ve gözlenen yöndeki değişimi doğrular; tek başına host değişiminin izole etkisini veya tüm kullanıcılardaki açılış kazancını kanıtlamaz.

Kaynaklar: [sorgu parametresi ve sır içermeyen açılış aşamaları](performance/jcef-packaged-startup-stages.json), [önceki gerçek sayfa kaydı](performance/jcef-fresh-before.json), [güncel paketin gerçek sayfa kaydı](performance/jcef-startup-after.json).

### RAM: tasarruf doğrulanmadı

Bellek için her seferinde yeni bir test IDE süreci açılarak yalnız 10.000 girişli senaryo çalıştırıldı. İlk önce/sonra çiftinde toplam çalışma kümesi tepesi **3.686,10 → 4.649,17 MiB** oldu: **963,07 MiB (%26,13) artış** gözlendi. Bu sonuç gizlenmedi; ancak iki koşulda renderer yaşam döngüsü aynı değildi. Önceki paket `localhost` backend'inden `127.0.0.1` fixture'a geçerken yeni renderer oluşturdu. Güncel paket, `127.0.0.1` backend'inden aynı hosttaki fixture'a geçerken başlangıç renderer'ını yeniden kullandı. CDP'de belge sayısı 1 → 2, layout nesneleri yaklaşık 249 bin → 511 bin çıktı; görünen DOM sayısı aynıydı. Dolayısıyla bu fark doğrudan ürün kodundaki bellek regresyonuna atfedilemez.

Dar kontrol koşusunda güncel paket yeni IDE sürecinde açıldı ve fixture hostu `localhost` seçilerek tekrar yeni renderer oluşturulması sağlandı. Yükleme sonundaki CDP verileri eski koşula yaklaştı: JS heap **428,00 → 426,68 MiB**, belge sayısı **1 → 1**, layout nesneleri **249.194 → 249.142**. İlk güncel koşudaki heap ise 785,67 MiB ve belge sayısı 2 idi. Aynı güncel ürün kodunun yeni renderer ile büyük artışı tekrar etmemesi, ilk gözlemin renderer yaşam döngüsüne duyarlı olduğunu gösterir; yaklaşık 1 GiB kalıcı tutmanın yeni memo kodundan kaynaklandığını kanıtlamaz.

| 10.000 giriş, ana iş yükü boyunca örneklenen tepe | Önce, yeni renderer | İlk güncel koşu, renderer yeniden kullanıldı | Kontrollü güncel koşu, yeni renderer |
|---|---:|---:|---:|
| Tüm gözlenen IDE ağacı | 3.686,10 MiB | 4.649,17 MiB | 3.811,63 MiB |
| JCEF süreçleri | 2.295,96 MiB | 3.267,36 MiB | 2.430,51 MiB |
| IDE/JVM süreci | 1.310,61 MiB | 1.303,78 MiB | 1.304,16 MiB |

Her sütun tek koşudur; değerler gerçek sürekli tepeyi değil alınan örneklerin en büyüğünü gösterir. Grup tepeleri farklı anlarda oluşabileceğinden satırlar toplanmaz. Kontrollü koşuda da eski sürüme göre RAM azalması görülmedi. Host yönü değişti ve IDE güven ekranından sonra Defender dışlama bildirimi görüldü; bu koşul kesin nedensel RAM A/B karşılaştırması veya yeni CPU tekrarı sayılmadı. Ana CPU tablosu aynı `clean-*` çiftlerine dayanmayı sürdürür.

Kontrollü koşuya eklenen **ayrı bellek tanısında**, akış/kaydırma bittikten sonra 15 saniye doğal bekleme sonunda JS heap 414,83 MiB; IDE ağacının son örneği 3.652,53 MiB, JCEF son örneği 2.270,48 MiB idi. Ardından CDP ile zorlanan GC yaklaşık 1,225 saniye sürdü. İki saniye sonra JS heap 413,78 MiB, IDE ağacı 3.607,88 MiB ve JCEF 2.229,11 MiB ölçüldü. Canlı JS heap yalnız 1,05 MiB azaldı. Zorlanan GC ürün özelliği değildir; bu değerler doğal kullanım kazancı olarak sunulmaz. Ayrıca GC, ilk yüksek bellekli renderer-reuse koşulunda çalıştırılmadığından o koşulun yüksek belleğinin GC ile kaybolduğu iddia edilmez. Ek 15 saniyelik tanı fazında görülen 3.872,10 MiB tepe, tablodaki ana iş yüküne dahil değildir.

Kaynaklar: [yeni IDE ile önce](performance/jcef-fresh-before.json), [renderer yeniden kullanılan ilk güncel koşu](performance/jcef-fresh-after.json), [yeni renderer ile kontrollü güncel koşu ve GC tanısı](performance/jcef-memory-controlled-after.json), [yeniden hesaplanan karşılaştırma](performance/jcef-comparison.json). Bellek sonuçları süreç çalışma kümelerinin toplamıdır; paylaşılan sayfalar birden fazla sayılabilir. JS heap yalnız renderer'ın JavaScript belleğidir; toplam RAM ile eşit değildir.

### Doğrulama, sınırlar ve tekrar üretim

Bu turdaki **154 odaklı regresyon testi** (**101 WebView + 39 Kotlin + 14 ölçüm yardımcısı testi**) ve paket derlemesi başarılı. Güncel paket: [`build/distributions/ai-bridge-0.10.zip`](../build/distributions/ai-bridge-0.10.zip). Bu sayı önceki bölümdeki test adetlerine eklenen tek bir birleşik toplam olarak yorumlanmamalıdır.

Kaynak örnekleyicinin toplamı benzersiz fiziksel RAM kullanımı değildir. Kapanan/yeniden kullanılan PID'ler CPU aralığını geçersiz kılar; iki örnek arasında doğup kapanan süreçler gözlenmeyebilir. İki uzun sohbet tekrarı, host başına üç açılış ve tekil bellek koşuları, diğer makineler veya gerçek kullanıcı geçmişleri için istatistiksel genelleme sağlamaz. 10.000 kaynak girişte yaklaşık 8.000 mesaj satırı hâlâ DOM'dadır; memo değişikliği geçmişi DOM'dan kaldırmaz. **Sıradaki kaynak yönetimi önceliği backend geçmiş önbelleğine bayt bütçesi koymak ve aynı oturumun eşzamanlı yüklemelerini ortak bir yükleme işi üzerinden paylaşmaktır.** Bu turda bunlar uygulanmadı.

Tekrar üretim için önce ve sonra sürümlerinin üretim `dist` çıktıları ayrı dizinlerde korunmalı; aynı senaryo, panel boyutu ve makine kullanılmalıdır. Komutlardaki PID, backend URL'si ve `dist` yolu test sandbox'ından alınmalıdır. Kullanıcının açık IDE'sinin PID'si kullanılmaz.

```bash
bash ./scripts/build.sh wv-build
bash ./scripts/build.sh build-plugin
bash ./scripts/build.sh ide-perf-launch --prepare --run-id perf-local --debug-port 9231
bash ./scripts/build.sh ide-perf-launch --launch --run-id perf-local
```

`--launch` sahiplik takibi için açık kalır. Ayrı terminalde, test IDE'sinin ilk kurulum ekranları geçilip AI Bridge paneli açıldıktan sonra:

```bash
bash ./scripts/build.sh ide-perf-launch --status --run-id perf-local
bash ./scripts/build.sh ide-bench --pid '<IDE_PID>' --debug-port 9231 --backend-url 'http://127.0.0.1:<BACKEND_PORT>/sessions/new?diagnostics=performance' --dist '<URETIM_DIST_DIZINI>' --entries 100,1000,10000 --output docs/performance/jcef-local.json
bash ./scripts/build.sh ide-bench --pid '<IDE_PID>' --debug-port 9231 --backend-url 'http://127.0.0.1:<BACKEND_PORT>/sessions/new?diagnostics=performance' --dist '<URETIM_DIST_DIZINI>' --startup-hosts --output docs/performance/jcef-startup-hosts-local.json
bash ./scripts/build.sh ide-perf-launch --stop --run-id perf-local
```

Bellek tanısı için ayrıca yeniden başlatılmış test IDE'sinde, normal CPU koşularından ayrı çalıştırın:

```bash
bash ./scripts/build.sh ide-bench --pid '<YENI_IDE_PID>' --debug-port 9231 --backend-url 'http://127.0.0.1:<BACKEND_PORT>/sessions/new?diagnostics=performance' --dist '<GUNCEL_URETIM_DIST_DIZINI>' --entries 10000 --fixture-host localhost --memory-diagnostics --output docs/performance/jcef-memory-local.json
```

`--fixture-host` yalnız `localhost` veya `127.0.0.1` kabul eder; renderer kimliği ve belge sayısı çıktıdan ayrıca kontrol edilmelidir. `--memory-diagnostics`, normal iş yükünden sonra 15 saniye doğal bekleme, `HeapProfiler.collectGarbage` ve iki saniye ek bekleme uygular. Dosyanın genel kaynak özeti bu ek fazları içerir; normal önce/sonra karşılaştırmasında yalnız load/idle/stream/scroll fazları kullanılmalıdır.

Launcher, kısa `%USERPROFILE%/.abperf/<run-id>` dizininde kendine ait profili oluşturur ve tanı bayrağını yalnız bu IDE'de açar. Benchmark, debug portunun verilen IDE ağacına ait olduğunu ve JCEF işaretini doğrular. Normal sohbet benchmark'ı ile host karşılaştırması ayrı çalıştırılır; gerçek backend URL'si sonunda geri yüklenir. Paket değişiminde önce bu test IDE'si durdurulmalı, sonra `bash ./scripts/build.sh ide-perf-launch --update-plugin --run-id perf-local --plugin '<PLUGIN_ZIP>'` kullanılmalıdır. Bu mod yalnız kendi manifestiyle doğrulanmış, durmuş sandbox'ın plugin paketini değiştirir; test profili ayarlarını korur. Ölçümlerden sonra test IDE'si kendi launcher'ı üzerinden durduruldu; kullanıcının açık IDE'si korundu. CRLF bulunan bu ortamda komutlar önceki bölümdeki Git Bash `-o igncr` yönlendirmesiyle çalıştırılır. Derleme süresi kullanıcı açılış süresi olarak raporlanmaz.

## Geçmiş önbelleği bütçesi ve ortak yükleme — 24 Ekim 2026

Backend geçmiş önbelleği artık **64 MiB tahmini veri bütçesi** ve **en fazla dört oturum** ile sınırlandırıldı. Sınırlardan biri aşılınca en uzun süredir kullanılmayan tamamlanmış kayıt çıkarılır; önbellek isabeti kullanım sırasını yeniler. Tek başına bütçeyi aşan oturum kullanıcıya eksiksiz döner, ancak önbellekte tutulmaz ve küçük sıcak kayıtları gereksiz yere boşaltmaz. Diskteki JSONL dosyaları değiştirilmez.

Tahmin, ayrıştırılmış nesneleri ve UTF-16 metinleri dolaşır; tüm geçmişi yeniden JSON'a çevirip büyük bir metin kopyası oluşturmaz. Bütçe aşılır aşılmaz tahmin durur ve yalnız yeni snapshot'ta hesaplanır. **64 MiB toplam Node/IDE RAM sınırı değildir:** aktif okumalar, çağıranın tutmaya devam ettiği sonuçlar ve V8'in gerçek nesne maliyeti bu tahminin dışındadır.

Aynı oturum dosyasının aynı sürümünü isteyen tam geçmiş ve farklı sayfa yüklemeleri tek okuma/ayrıştırma işini paylaşır. Dosya sürümü değişirse yeni yükleme başlar; eski iş yeni sonucu ezemez. Hatalı işler bekleyen işler tablosundan temizlenir ve sonraki çağrı yeniden deneyebilir.

Geçerlilik kontrolü ana dosyaya ek olarak alt ajan dosyalarının boyut ve zaman bilgilerini de kapsar. Böylece klasörün zamanı değişmese bile mevcut alt ajan dosyasına eklenen çıktı görünür. Okuma sırasında değişen veya alt dosyası okunamayan sonuç önbelleğe alınmaz; mevcut ana geçmişi gösterme davranışı korunur.

**Kısa doğrulama:** IDE veya tarayıcı açılmadan, tek test işçisiyle **29 test geçti** (Vitest toplamı 1,34 saniye). Backend TypeScript kontrolü de başarılı. Bütçeli LRU, büyük kayıtların eksiksiz dönüşü, ortak okuma, hata sonrası tekrar deneme, eski/yeni yükleme yarışı ve alt ajan append invalidasyonu kapsandı.

```bash
bash ./scripts/build.sh be-test src/core/features/__tests__/sessionHistoryCache.test.ts src/core/features/__tests__/loadSessionMessages.test.ts --maxWorkers=1
bash ./scripts/build.sh be-lint
```

Bu tur kaynak kodunu ve backend testlerini günceller; önceki bölümdeki eklenti ZIP'i yeniden paketlenmedi. Sıradaki rapor önceliği, yavaş WebSocket alıcısı için kayıpsız tampon bütçesidir.

## WebSocket gönderim bütçesi — 24 Ekim 2026

Ana WebSocket kanalındaki tek alıcıya gönderim, oturum yayını, genel yayın ve log yayını artık aynı bütçeli göndericiyi kullanır. Her bağlantının **2 MiB tahmini bekleyen metin bütçesi** vardır. Gönderici aynı anda tek frame gönderir; `bufferedAmount` **256 KiB** eşiğine ulaşırsa yeni gönderimi bekletir. Normal, sıkışmamış aktarımda disk kullanılmaz ve ek kütüphane eklenmedi.

RAM bütçesini aşan mesajlar bağlantıya özel geçici disk kuyruğuna yazılır. Kuyruk, **4 MiB hedefli dosya parçaları** ve sabit sayıda dosya tanıtıcısıyla ilerler; tek büyük mesaj bölünmeden tutulur. Taşma başladıktan sonra yeni mesajlar aynı kuyruğun sonuna eklenir. CLI olayları, izin yanıtları ve diğer IPC mesajları birleştirilmez, atılmaz veya yeniden sıralanmaz; mevcut alanlar ve serileştirilmiş içerik korunur. Okunmuş parçalar ve boşalan kuyruk silinir; bağlantı kapandığında veya backend durdurulduğunda dosyalar, bekleyen veriler ve zamanlayıcılar temizlenir. Gerçek ağ/disk hatası loglanır ve bağlantı 1011 koduyla kapatılır; hata sessizce yutulmaz.

**Bütçenin sınırı:** 2 MiB, V8 heap veya toplam süreç RAM ölçümü değil, bekleyen metinler için muhafazakâr bir maliyet tahminidir. Aktarılan tek frame, serileştirme ve diskten okuma sırasında oluşan geçici kopyalar ayrıca yer tutar; tek büyük geçmiş mesajı bu tutarı aşabilir. Disk kuyruğunun kapasitesi ayrıca sınırlandırılmadı; alıcı sürekli geride kalırsa disk kullanımı artar. Mevcut üreticiler senkron/void API kullandığı için taşma yazımı senkrondur: sınırsız asenkron yazma zincirinde RAM birikmesi önlenir, ancak yavaş disk Node olay döngüsünü ve diğer alıcıları geciktirebilir.

**Teslim garantisinin sınırı:** Sıralı ve mesaj atılmadan aktarım, bağlantının açık kaldığı ve ağ/depolamanın sağlıklı olduğu durum içindir. Protokole istemci ACK'i veya yeniden bağlanma günlüğü eklenmedi. Bağlantı kopması, süreç çökmesi ya da disk dolması sonrasında eksiksiz yeniden teslim garantisi verilmez; çöküşte kalan geçici dosyalar için kurtarma mekanizması yoktur.

**Kısa doğrulama:** IDE veya tarayıcı açılmadan, tek işçili backend testleri çalıştırıldı. Ana kanal, gönderici ve log kanalı için **129 test geçti**; üç Vitest koşusunun toplam süresi yaklaşık **2,36 saniye**. Backend TypeScript kontrolü başarılı. Testler küçük bütçelerle disk taşmasını ve parça geçişini zorlar; Unicode içerik, büyük mesaj, FIFO sırası, hızlı/yavaş alıcı ayrımı, `bufferedAmount` beklemesi, send/disk hatası ve kapanış temizliğini doğrular. Log kanalında hata logunun başarısız alıcıya tekrar gönderilmemesi de kapsandı. Bu tur gerçek IDE CPU/RAM ölçümü veya performans kazancı iddiası içermez.

```bash
bash ./scripts/build.sh be-test src/ws/__tests__/budgeted-sender.test.ts src/ws/__tests__/connection-manager.test.ts src/ws/__tests__/connection-manager.shutdown.test.ts --maxWorkers=1
bash ./scripts/build.sh be-test src/ws/__tests__/connection-manager.backpressure.test.ts src/ws/__tests__/connection-bridge-routing.test.ts src/ws/__tests__/editor-context-route.test.ts src/ws/__tests__/ide-selection-route.test.ts src/ws/__tests__/status-route.test.ts --maxWorkers=1
bash ./scripts/build.sh be-test src/logging/__tests__/log-ws.backpressure.test.ts --maxWorkers=1
bash ./scripts/build.sh be-lint
```

Kaynak kodu ve testler güncellendi; eklenti ZIP'i yeniden paketlenmedi.

## Sınırlı asenkron WebSocket kuyruğu ve üretici beklemesi — 24 Ekim 2026

Önceki bölümdeki sınırsız disk kuyruğu ve senkron dosya işlemleri kaldırıldı. Her bağlantı artık **en fazla 64 MiB uzunluğunda tek bir halka dosya** kullanır. Okunan alan yeniden kullanılır; tüketilmiş dosya öneki veya dosya parçası listesi büyümez. Oluşturma, yazma, okuma, kapatma ve silme `fs/promises` üzerinden asenkrondur. Aynı göndericide tek dosya işlemi akışı yürür; sınırsız asenkron yazma zinciri oluşturulmaz.

**2 MiB tahmini RAM kuyruğu** ve **256 KiB soket eşiği** korunur. RAM ve disk ilerleyemediğinde `send()` kapasite bekler. CLI stdout okuyucusu mevcut chunk içindeki satırları sırayla bekler ve bu sırada borudan yeni veri okumaz. İstek handler'ları gönderimi bekler; normal WebSocket isteklerinde en fazla 16 handler çalışır ve giriş soketi duraklatılır. Mevcut TCP okumasında çözülmüş mesajlar sırayla korunur. Login/kontrol işlemleri normal işlem yuvalarından ayrıdır; Kotlin RPC ayrı kanalda kalır.

Arka plan çıktı, ayar ve review izleyicileri, gönderim beklerken yeni payload dizileri biriktirmez; tek okuma/gönderim işi ve bir yeniden okuma isteği tutar. Bu, dosya değişikliği bildirimlerinin ardından en güncel durumu tekrar okumaktır; CLI olaylarını atma veya birleştirme değildir. CLI kapanışı son satırın gönderim kabulünü bekler. Tamamlanan görevin yuvası da sonuç ve bağlam bildirimi kabul edilmeden bırakılmaz; yeni turun eski turun sonucunu geçmesi önlenir.

**Kullanıcının seçtiği log politikası:** `console.*` üreticileri bekleyemediğinden log gönderiminde tampon kabul kotası dolarsa yalnız ilgili `/logs` bağlantısı açık hata ve 1011 koduyla kapatılır. Asenkron disk yazımı henüz RAM'i boşaltamamışsa bu durum 64 MiB disk dolmadan da gerçekleşebilir. Sohbet bağlantısı bu log kotası nedeniyle kapatılmaz. Log kanalı için kayıpsızlık iddiası yoktur.

**Sınırlar:** Sohbet kuyruğu, bağlantı ve depolama sağlıklı kaldığında mesajları FIFO sırasında korur. Tampon dolunca üretimin beklemesi bilinçli bir davranıştır; aynı yayını paylaşan yavaş alıcı kaynağın ilerlemesini de yavaşlatabilir. Kota disk dosyasının uzunluğuna ilişkindir; dosya sistemi ayırma birimi/metadata maliyeti ayrıca bulunur. RAM değeri toplam heap sınırı değildir: etkin üreticinin kabul bekleyen mevcut mesajı, mevcut giriş chunk'ı, tek soket frame'i ve disk I/O geçici kopyası ayrıca yer tutar. Çok büyük tek mesaj disk kotasını aşacak şekilde yazılmaz; sırası gelince doğrudan sokete gider. Yeni üreticiler de `send()` sonucunu beklemelidir; bu sözleşmenin yok sayılması bekleyen çağrılarda bellek biriktirebilir. Yeniden bağlanma ACK/replay veya süreç çökmesi sonrası teslim garantisi eklenmedi.

**Doğrulama:** IDE/tarayıcı açılmadan ve tek test işçisiyle toplam **258 benzersiz ilgili test geçti**; backend TypeScript kontrolü ve diff boşluk kontrolü başarılı. Kuyruk testleri gerçek geçici dosyalarda küçük kotaları defalarca doldurup halka dosyanın fiziksel uzunluğunu kontrol eder. Geciktirilmiş asenkron yazım sırasında zamanlayıcının çalışması, dolu kotada üreticinin beklemesi/yeniden başlaması, Unicode/FIFO eşitliği, büyük mesaj, senkron callback, kapanış/I/O yarışı ve log kotasının sohbetten ayrılığı doğrulandı. Ayrıca CLI izin/sonuç/kapanış sırası, yeni tur sırası, istek girişi ve izleyici birikmesi test edildi. Bunlar kontrollü regresyon testleridir; gerçek IDE CPU/RAM kazancı ölçümü değildir.

Örnek kısa tekrar:

```bash
bash ./scripts/build.sh be-test src/ws/__tests__/budgeted-sender.test.ts src/ws/__tests__/connection-manager.backpressure.test.ts src/logging/__tests__/log-ws.backpressure.test.ts --maxWorkers=1
bash ./scripts/build.sh be-test src/core/__tests__/cli-jsonl-stream.test.ts src/core/__tests__/claude-process.task-lifecycle.test.ts --maxWorkers=1
bash ./scripts/build.sh be-lint
```

Kaynak kodu ve testler güncellendi; IDE açılmadı ve eklenti ZIP'i yeniden paketlenmedi.

## Arayüz, açılış ve kaynak maddelerinin uygulanması — 24 Ekim 2026

Bu bölüm, raporun 1, 2, 3.1, 4, 6.1 ve 6.2 maddeleri, 3.3'teki arka plan çıktısı fırsatı ve 5.2'nin bir kısmı için yapılan uygulamayı kaydeder. Sonuçlar kaynak kodu, regresyon testleri ve üretim WebView çıktısına dayanır. IDE açılmadı, Computer Use kullanılmadı ve gerçek JCEF ölçümü tekrarlanmadı. Bu nedenle kabul ölçütlerinin ölçüm gerektiren kısımları (p50/p95 açılış, RAM, süreç sayısı, kullanıcı testi) hâlâ açıktır. Yeni ürün bağımlılığı eklenmedi; Radix ve TanStack Virtual de eklenmedi.

### Uygulanan değişiklikler

**1.1 Ortak pencere davranışı.** Yeni `Dialog` bileşeni ve `useDismissableLayer` tek bir katman yığını kullanır. Klavyeyi yalnız en üstteki katman alır ve Escape yalnız o katmanı kapatır; iç içe açılan bir seçim menüsü önce kendisi kapanır. Modal katmanda Tab pencere içinde döner, dışarı kaçan odak geri çekilir ve pencere kapanınca odak onu açan öğeye döner. Pencere `document.body` altına portal ile çizilir ve `role="dialog"` ile `aria-modal="true"` taşır. Portal olayları React ağacında yukarı kabarcıklandığı için arka plan tıklamaları durdurulur; önceden pencere içindeki tıklama arkadaki mesaj eylemine ulaşabiliyordu. Bu yapıyı kullananlar: `ConfirmDialog`, `ConversationDialog`, gömülü olmayan `McpModal`, `SettingsOverlay`, ayrıca modal olmayan katman olarak `Select`.

**1.2 Yoğunluk.** Görünüm ayarlarına “Kompakt” (varsayılan) ve “Rahat” seçenekleri olan `uiDensity` eklendi. Backend başka değerleri reddeder; proje kapsamında “ayarlanmadı” seçeneği genel değere döner. Rahat görünümde yazı boyutu değişmez, ancak:

- düğmeler en az 36 px, gönder düğmesi 36×36 px olur;
- mesaj gezgini 18 px'ten 28 px'e çıkar;
- ayar satırları 16 px dikey boşluk alır;
- mesaj satır yüksekliği en az 1,75 olur.

Yoğunluk değişince okunmakta olan mesaj yerinde kalır: görünür ilk mesaj sabitlenir ve kaydırma konumu kaymaya göre düzeltilir.

**2.1 Onay kısayolları.** Odak bir düğme, bağlantı veya form kontrolündeyken Enter artık o kontrolün kendi davranışına bırakılır. Dosya adı ya da küçültme düğmesi bu yüzden izin eylemi tetiklemez. Seçili izin seçeneği Enter ile yalnız odak sayfa gövdesindeyken çalışır. Rakam ve ok tuşları yalnız odak gövdede veya panelin kendi seçenek düğmesindeyken etkilidir. IME girişi, değiştirici tuşlu kombinasyonlar ve açık bir pencere varken bu kısayollar devre dışıdır. Escape panel dışından da iptal eder.

**2.2 Ayar taslağı ve kayıt durumu.** Ortak `useSavedSetting` her alanın değerini yerel taslakta tutar. Revizyon sayacı, eski bir yanıtın son yazılanı ezmesini engeller. Satırda “Kaydediliyor”, “Kaydedildi” ya da “Kaydedilemedi — Tekrar dene” görünür. Başarısız kayıt taslağı silmez ve backend'den gelen güncelleme kaydedilmemiş taslağı ezmez. Ayarlar kapanırken bekleyen kayıt gönderilir; sonradan başarısız olursa bildirim çıkar.

- Yanıt dili alanı 400 ms bekleyerek kaydeder; odaktan çıkışta ve Enter'da hemen kaydeder.
- Anahtarlar anında kaydeder ve kayıt sürerken devre dışı kalır.
- Bu yolu kullanan ayarlar: yanıt dili, Ctrl/Cmd+Enter ile gönderme, `.gitignore`'a uyma, dosya checkpoint'i, limitte otomatik devam, düşük kaynak modu ve yoğunluk.
- Claude ayar yazımları dizin ve anahtar başına sıraya alınır.

**2.3 İlk kullanım ve ayar araması.** Boş sohbette üç başlangıç düğmesi var: “Projeyi açıkla”, “Seçili kodu incele”, “Bir değişiklik planla”. Bunlar mesaj göndermez; metni mevcut taslağın sonuna ekler, metin de dosyaların henüz düzenlenmemesini ister. Altındaki satır proje klasörünü ve izin modunun açıklamasını gösterir.

Ayarların üstünde küçük bir arama var. Dokuz hedefi, Türkçe ve İngilizce kullanıcı kelimeleriyle (RAM, izin, Enter, diff, yoğunluk…) bulur. Büyük/küçük harfe ve Türkçe karakterlere duyarsızdır; aranan her kelime eşleşmelidir. Bir sonuç seçilince:

- ilgili sayfa açılır ve kapalı ayrıntı bölümü genişler;
- ayar ortalanır, ilk kontrolüne odaklanılır ve ayar çerçevelenir;
- sonuç satırında ayarın kapsamı yazar.

**3.1 Boşta CLI bütçesi.** Çalışan görev sınırından ayrı bir boşta süreç bütçesi eklendi. En çok iki boşta CLI sıcak tutulur. Beş dakikadan uzun boşta kalan fazla süreçler en eskisinden başlanarak kapatılır; 15 dakikayı geçen her boşta süreç kapatılır. Tarama 60 saniyede bir yapılır ve süreci açık tutmaz.

Bir süreç şu durumlardan biri sürerken kapatılmaz:

- akış veya bekleyen izin/kontrol isteği;
- henüz sonuç alınmamış tur;
- bekleyen yeniden başlatma veya başlatma;
- API kurtarması;
- çalışan workflow;
- kuyruktaki ya da çalışan görev.

Kapatma süreç ağacını sonlandırır (3 saniye sonra zorla). Kullanıcıya hata veya akış sonu gösterilmez; sonraki mesaj aynı oturumu `--resume` ile açar. Hiç kullanılmamış ön ısıtılmış CLI'nin ayrı 10 dakikalık sınırı korunur. Ayrıca CLI'ye henüz yazılmamış, başlamakta olan bir kullanıcı mesajı durdurulunca hemen iptal edilir.

**3.3 Arka plan çıktısı.** Her dosya için tek izleyici, okuyucu ve UTF-8 çözücü vardır.

- Yeni izleyici son 200.000 karakterlik snapshot alır; sonra yalnız eklenen bayt aralığı `offset`/`endOffset` ile gönderilir.
- Dosya kimliğinin değişmesi (rotasyon), dosyanın küçülmesi (truncate) veya offset'ten önceki 64 baytın değişmesi açık bir `reset` üretir. Reset son 600.000 baytı okur; eklemeler 64 KiB'lık parçalarla okunur.
- Çok baytlı karakterler parça sınırında bölünmez. Güncellemeler en fazla saniyede beş kez gönderilir.
- WebView'a beklenmeyen bir offset gelirse yeni snapshot ister.

**4.1 Tembel görünüm ve dil katalogları.** Ayarlar, oturum paneli, diff sayfası ve tünel penceresi açıldıklarında yüklenir. Yükleme sırasında durum metni, hata olursa “Yeniden dene” görünür ve başarısız bir parça sohbetin yerine geçmez.

Pakette yalnız İngilizce `common` ve `commandPalette` katalogları bulunur. Açılışta seçili dil ve İngilizce için `common`, `commandPalette` ve `notifications` yüklenir; diğer namespace'ler sayfaları açılınca gelir. Bu turda iki eksik kapatıldı:

- Sohbet içi diff incelemesi diff sayfasını statik olarak içe aktarıyordu, bu yüzden sayfa ilk pakette kalıyordu. İnceleme de artık sayfayı ihtiyaç anında yüklüyor.
- Başarısız bir dil kataloğu tek denemeden sonra o oturum boyunca İngilizcede kalıyordu. Artık i18next'in kendi geri çekilmesiyle beş kez daha deneniyor (350 ms'den başlayarak). Var olmayan bir katalog denenmez.

**4.2 Restore sırasında yalnız aktif sekme.** Tool window açılışı artık kayıtlı sekmeleri tek tek seçmiyor. Önce aktif sekme oluşturulup seçilir; diğerleri başlık ve panel olarak, kayıtlı sıraları korunarak eklenir. JCEF yalnız görünen panelde oluştuğu için açılışta yalnız aktif sohbet browser başlatır. Kayıtlı aktif sekme yoksa son kaydedilen sekme kullanılır.

**5.2 (kısmi).** Tamamlanmış, araç veya akıl yürütme kartı içermeyen düz metin yanıtlar, ölçüldükten sonra görünüm dışında kalırsa ağır alt ağaçlarını bırakır; yerlerinde aynı yükseklikte bir yer tutucu kalır. Seçim, odak ya da etkileşim içeren satırlar mounted kalır. Satır sarma, zoom, tema veya yoğunluk değişince ölçüler sıfırlanır.

**6.1 Görev durumu.** Sohbetin altında tek bir durum satırı var. Öncelik sırası:

1. bağlantı kesik — “işin durumu doğrulanamıyor”;
2. onay veya cevap bekleniyor;
3. sağlayıcı yeniden denemesi bekleniyor;
4. kuyrukta;
5. yanıt sürüyor;
6. mesaj gönderiliyor;
7. yanıt bitti, arka plan işi sürüyor.

Ekran okuyucu yalnız bu aşama metnini `aria-live="polite"` ile okur; token ve süre değişimlerini okumaz. Arka plan işi varsa:

- “N arka plan işi” düğmesi mevcut görev panelini açar;
- “Bu yanıtı durdur” düğmesi onay istemez;
- “Arka plan işlerini durdur” ve yanıt sürerken “Yanıtı ve arka plan işlerini durdur” onay ister. Bu turda, yalnız arka plan işi varken onay metninin yanıttan da söz etmesi düzeltildi.

API yeniden denemesi beş saniyeyi geçince hata türü, “deneme N/M” ve sonraki denemeye kalan süre gösterilir.

**6.2 Görüntüleme ve akış hataları.** Hata veren bir araç kartı artık kaybolmuyor. Kart araç adını ve bilinen durumu gösterir (tamamlandı, araç hata bildirdi, reddedildi, sürüyor, sonuç gelmedi). Altında “Görünümü yeniden dene”, “Ham sonucu göster” (32.000 karakterlik önizleme) ve “Sonucun tamamını kopyala” var. Yeniden deneme yalnız yeniden çizer; backend'e mesaj gitmez, araç tekrar çalışmaz. Araç verisi değişince hata sınırı kendiliğinden sıfırlanır.

Backend'de JSON ayrıştırma hatası ile olay işleme hatası ayrıldı. Yalnız ayrıştırılamayan satır “Non-JSON CLI output” olarak loglanır. İşleme hatası `claude_stream/stdout` katmanıyla backend hatası olarak raporlanır; geçerli JSON artık yanlış etiketlenmez. Süreç kapanışı son satırın işlenmesini bekler, ardından akış sonunu gönderir.

### Başlangıç dili ve başlangıç hatası (6.1)

IDE'nin, sohbet sayfası henüz yokken çizdiği yükleme ve hata metinleri artık seçili arayüz dilinde. Metinler `src/main/resources/messages/StartupBundle*.properties` dosyalarındadır: 9 dil, 16 anahtar.

**Dilin aktarılması.** Dil ayarının sahibi backend olduğu için Kotlin ayar dosyasını okumaz. Backend genel `uiLanguage` değerini iki anda yeni `UI_LANGUAGE_CHANGED` bildirimiyle gönderir: RPC bağlantısı kurulurken ve genel kayıtta. Kotlin değeri `PropertiesComponent` içinde önbelleğe alır. Proje kapsamlı kayıt gönderilmez, çünkü bu önbellek IDE geneline aittir. Hiç bildirim gelmemişse metin İngilizcedir. Paketler JVM'in varsayılan dil yedeğine düşmeden aranır; Türkçe işletim sisteminde İngilizce seçen kullanıcı Türkçe metin görmez.

**Yükleme metni.** Etiket önce “Sohbet hazırlanıyor...” başlığını, altında daha küçük ve soluk teknik aşamayı gösterir (ör. “Node.js aranıyor...”). Sayfa yüklenirken tek satır “Sohbet yükleniyor...” kalır. `webview/index.html` aynı metni önbellekteki dile göre gösterir; IDE etiketinden sayfanın yer tutucusuna geçerken metin değişmez. İki tarafın aynı metni taşıdığını Kotlin testi denetler. Loglardaki İngilizce aşama metinleri değişmedi.

**Hata ekranı.** Başlangıç hatası artık tek başlık ve tek neden gösterir. Önceki çalıştırmadan kalan bir backend algılanırsa birincil eylem “Eklenti arka ucunu yeniden başlat”, ikincisi “Yeniden dene” olur; aksi halde yalnız “Yeniden dene” görünür. Ham hata, son backend çıktısı ve geliştirme ortamı notu ana metinden çıkarılıp kapalı “Ayrıntılar” alanına taşındı. Buradaki metin hata raporuna eklenebilsin diye İngilizcedir; “Ayrıntıları kopyala” tamamını panoya alır.

**Bağlantı banner'ı.** Banner, yeniden bağlanma metninin yanında bağlantının ne zamandır kesik olduğunu `m:ss` biçiminde gösterir; bir saati geçince `s:dd:ss`. Sayaç bağlantı dönünce sıfırlanır. Yalnız rakam kullandığı için çeviri gerektirmez. Otomatik yeniden bağlanma (iki saniyede bir) sürdüğü ve bağlantı katmanında bunu elle tetikleyecek bir yol olmadığı için ayrı bir “Tekrar bağlan” düğmesi eklenmedi.

### İlk JavaScript yükü

| Ölçüm | 23 Ekim sonrası | Bu tur | Fark |
|---|---:|---:|---|
| HTML'in yüklediği ilk JavaScript, sıkıştırılmamış | 2.636.173 byte | 1.920.241 byte | 715.932 byte, %27,16 azalma |
| Aynı dosya, gzip -9 | 814.781 byte | 580.621 byte | 234.160 byte, %28,74 azalma |
| İlk CSS, sıkıştırılmamış | 270.653 byte | 272.200 byte | 1.547 byte artış |

Ölçüm önceki turun yöntemini kullanır: `wv-build` çıktısında `index.html`'in doğrudan yüklediği dosyalar, gzip seviyesi 9. Fark yalnız tembel yüklemeye ait değildir; aynı turda eklenen yeni arayüz kodu da içindedir. Açılıştan sonra istenen dil katalogları ve açılınca yüklenen görünümler bu sayıya girmez. Gerçek JCEF açılış süresi ölçülmedi; bayt azalması tek başına açılışın hızlandığını kanıtlamaz. Ham sonuç: [bundle — tembel görünümler](performance/startup-bundle-deferred-views.json).

### Doğrulama

- **WebView:** 380 test dosyasında **3653 test geçti**, 3 atlandı, başarısız yok. `wv-lint` ve `wv-build` başarılı.
- **Backend:** **2448 test geçti**, 45 atlandı, 3 başarısız.
  - İkisi bu makinede temiz HEAD'de de başarısız olan bilinen Windows sınırlarıdır: `loadBackgroundTaskOutput` sembolik bağ testi (Windows `EPERM`) ve `forkSession` ESM spy testi.
  - Üçüncüsü iki canlı süreç taramasını karşılaştıran `windows-processes-helper` testidir. Tam koşuda eşzamanlı test işçileri yüzünden iki taramanın ortak süreç oranı %88'de kaldı (eşik %90); tek başına çalıştırıldığında geçti.
  - `be-lint` ve `be-build` başarılı.
- **Kotlin:** `test` görevi **561 test** çalıştırdı; 7 atlandı, başarısız yok. Yeni `StartupTextTest` ve `UiLanguageParamTest` bu sayıya dahildir.
- Eklenti ZIP'i yeniden paketlenmedi ve Plugin Verifier bu turda çalıştırılmadı.

```bash
bash ./scripts/build.sh wv-test
bash ./scripts/build.sh wv-lint
bash ./scripts/build.sh wv-build
bash ./scripts/build.sh be-test
bash ./scripts/build.sh be-lint
bash ./scripts/build.sh test
```

Gradle komutları bu makinede JDK 17 ister. Örneğin: `JAVA_HOME="C:\Users\Birkan\.jdks\jdk-17.0.20.1+1" bash ./scripts/build.sh test`.

### Uygulanmayanlar ve kalan sınırlar

**Bilerek uygulanmayanlar.** Rapor bu maddeleri ölçüm veya uyumluluk şartına bağladığı için uygulanmadı:

- 5.2'nin tam DOM penceresi ve TanStack Virtual (önce profilleme ve prototip ister);
- 5.3'ün Shiki worker'ı (Chromium 104/JCEF uyumluluğu doğrulanmadı);
- JCEF pasif sekme bütçesi (ölçüm sonrasına bırakılmıştı).

**Ortak pencere.** Ortak pencere davranışı henüz şu pencerelere yayılmadı; bunlar kendi Escape ve odak kodunu kullanır: tünel ve giriş pencereleri, sekme yeniden adlandırma, kaynak çekmecesi, ajan transcript'i, hesap kullanımı, proje bilgisi, sohbet içi diff incelemesi, arka plan ve zamanlanmış mesaj panelleri, görsel önizleme. Arka plan `inert` yapılmıyor; yalnız `aria-modal` ve odak döngüsü uygulanıyor.

**Görev durumu satırı.** Rapordaki tablonun iki satırı bu durum satırında yok: araç bazlı metin (“Test komutu çalışıyor”) ve “3 dosya değiştirildi” özeti. Kuyruk yönetimi ayrı bileşeninde kaldı.

**Ayar araması.** Diğer dillerde yalnız çevrilmiş etiketle eşleşir. Sonuçlar arasında ok tuşlarıyla gezinilemez ve vurgu bir sonraki aramaya kadar kalır. “Kaydedildi” durumu kendiliğinden silinmez. Uygulama ayarlarındaki diğer yazımlar (Claude ayarları dışındakiler) sıraya alınmaz.

**Akış hataları.** Hata raporlarına tanı kimliği eklenmedi. Olay işlenirken bir yan etki adımı hata verirse o olay WebView'a iletilmez: aktarım “en fazla bir kez”dir, “tam bir kez” değildir.

**Arka plan çıktısı.** Aynı WebView bağlantısında aynı dosyayı izleyen iki görünüm ayrı sayılmaz; biri kapanınca diğerinin güncellemesi durabilir. Mevcut iki tüketici aynı transcript penceresinde olduğundan birlikte açılmazlar.

**Dil katalogları.** Beş yeniden deneme de başarısız olursa o namespace oturum boyunca İngilizce yedekte kalır.

**Başlangıç dili.** İlk kurulumda, backend henüz hiç bağlanmamışken dil bilinmez ve metin İngilizcedir. Dil değişikliği sonraki yükleme veya hata ekranında görünür.

**Ölçülmeyenler.** Yoğunluk için kontrast ile 320/420/800 px panel kontrolü yapılmadı. Boşta CLI bütçesinin RAM ve süreç sayısı etkisi, 1/5/20 sekmede açılışta oluşan JCEF sayısı ve 30 saniyelik ilk kullanım testi ölçülmedi.

**Kullanılmayan kod.** Restore için eski sıralama yardımcısı ve tek seferlik arka plan çıktısı okuyucusu artık yalnız testlerde kullanılıyor.

## Kod dayanakları

Bağlantılar inceleme anındaki dosya ve başlangıç satırına gider; sonraki düzenlemelerde satırlar değişebilir.

[K01]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/SettingsPage/SettingsOverlay.tsx:13
[K02]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/styles/workbench.css:57
[K03]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/ApprovalPanel/useApprovalKeyboard.ts:40
[K04]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/utils/typingTarget.ts:17
[K05]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/PermissionBanner/TitleWithFileLink.tsx:31
[K06]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/SettingsPage/General/index.tsx:67
[K07]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/contexts/ClaudeSettingsContext.tsx:100
[K08]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/EmptyState.tsx:5
[K09]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/backend/src/core/features/task-limiter.ts:12
[K10]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/src/main/kotlin/com/birkankader/aibridge/services/ClaudeCodeBrowserService.kt:277
[K11]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/backend/src/core/features/loadSessionMessages.ts:171
[K12]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/backend/src/core/features/loadSessionMessages.ts:269
[K13]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/backend/src/ws/connection-manager.ts:442
[K14]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/backend/src/core/features/backgroundTaskOutputWatcher.ts:47
[K15]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/backend/src/core/features/loadBackgroundTaskOutput.ts:68
[K16]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/App.tsx:6
[K17]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/i18n/config.ts:12
[K18]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/vite.config.ts:66
[K19]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/src/main/kotlin/com/birkankader/aibridge/hosting/ToolWindowHost.kt:78
[K20]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/hooks/useChatStream.ts:269
[K21]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/index.tsx:173
[K22]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/mergeToolResults.ts:69
[K23]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/groupIntoSendSections.ts:32
[K24]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/performance/MessageViewport.tsx:41
[K25]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/ChatMessageArea.tsx:173
[K26]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/useHiddenBulletCount.ts:69
[K27]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/utils/codePlugin.ts:34
[K28]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/message-renderers/components/CodeBlockWrapControls.tsx:34
[K29]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/ConnectionLostBanner.tsx:24
[K30]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/SessionHeader/dock/OverflowMenu.tsx:20
[K31]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/ChatInput/index.tsx:456
[K32]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/src/main/kotlin/com/birkankader/aibridge/toolwindow/realization/LoadingPhase.kt:8
[K33]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/index.html:115
[K34]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/src/main/kotlin/com/birkankader/aibridge/toolwindow/ClaudeCodePanel.kt:1676
[K35]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/pages/ChatPage/message-renderers/ToolRenderer.tsx:29
[K36]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/webview/src/components/StreamSafeErrorBoundary.tsx:78
[K37]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/backend/src/core/claude-process.ts:803
[K38]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/backend/src/core/features/runtime-resources.ts:61
[K39]: C:/Users/Birkan/Documents/ai-bridge-0.39-source/ai-bridge-source/src/main/kotlin/com/birkankader/aibridge/toolwindow/realization/PageCover.kt:104
