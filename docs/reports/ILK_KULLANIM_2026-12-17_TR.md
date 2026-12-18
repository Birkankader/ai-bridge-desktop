# AI Bridge’i ilk kez kullanırken nerede takıldım?

17 Aralık 2026 · Windows · AI Bridge 0.86.2 · Klasik görünüm · İngilizce ve Türkçe

**Önce dosya seçimini düzeltirdim.** Kök dizindeki README’ye tıklamak üzereyken arama listesi yer değiştirdi. Taslağı kontrol etmeseydim aynı adlı başka bir dosyayla devam edecektim. İkinci önceliğim, sohbetin ve zamanlanmış görevin hangi klasörde çalışacağını işlemden önce açıkça göstermek olurdu.

[Düzeltmelerin kontrolüne geç](#duzeltmeler)

## Nasıl denedim?

Önce arayüzdeki metin ve simgeleri izledim. Bir işe nereden başlanacağını, başka sayfadan geri dönünce neyin korunduğunu ve yanlış seçimden nasıl çıkılacağını denedim. Ardından bazı gözlemleri kaynak koduyla karşılaştırdım. Bu, bir kişinin yaptığı keşif testi. Sıralama kullanıcı sıklığına değil, yanlış işlem olasılığına ve toparlanma güçlüğüne dayanıyor.

- Uygulama mevcut profilin MCP sayfasını geri yükledi. Yeni kullanıcı rehberini açtım. Temiz kurulumun ilk açılışını görmedim.
- Pencereyi 1728 × 1035 ve 902 × 602 boyutlarında kullandım. Profilde açık tema, küçük yazı, kompakt yoğunluk ve düşük kaynak modu vardı. İzinleri atlama seçiliydi. Bunları kurulum varsayılanı saymadım.
- Depodaki 0.87.0 çalıştırılınca açık 0.86.2 örneği öne geldi. Sürümü uygulamadan doğruladım. `7339236d` ile `dce66c3f` arasında WebView değişiklikleri Ofis ve ilgili mesajlarla sınırlı. Bulguların tamamı 0.86.2 gözlemi.

## Önce ele alacağım dört sorun

### 1. Dosya ararken hedef imlecin altından kayıyor

**Deneme** — Birden çok projede README bulunan profilde Kod → yeni sohbet → `/` → projeden dosya seç → `@README.md`. Listeye dokunmadan bir süre bekledim. Aynı sorguyu doğrudan yazarak tekrarladım.

| Aynı noktada ne vardı? | İlk sonuçlar | Diğer projeler gelince |
|---|---|---|
| Üstteki dosya satırının merkezi | Yaklaşık 281. piksel | Yaklaşık 230. piksel |
| İlk tıklamak istediğim nokta | `README.md` | `bench/harness/README.md` |

İkinci denemede ilk görüntüyü yaklaşık 0,3 saniye sonra, diğerini yaklaşık 1,4 saniye daha bekleyerek aldım. Proje başlığı, başka proje bağlama açıklaması ve işaretli çalışma alanı kutusu eklenince satırlar yaklaşık iki satır yukarı taşındı. İlk denemede yanlış yol taslağa gerçekten girdi. Liste durulunca doğru dosyayı seçebildim. Taslağı temizledim, göndermedim.

**Düzeltme ölçütü** — Başlık ve alt bilgi için baştan yer ayırın veya diğer projeleri ayrı bir “Başka projelerde ara” adımına taşıyın. Geç gelen sonuçlardan sonra aynı noktaya tıklayınca aynı dosya seçilmeli. Başka projeye ait işlem ancak o proje hedeflendiğinde gösterilmeli.

### 2. Bulunamayan klasör normal bir sohbet gibi açılıyor

**Deneme** — Geri yüklenen bağlamdan sohbete döndüm. “Explain this project” önerisi ve etkin gönderme alanı vardı. Üç noktadan sağ paneli açınca şu üç cevabı aldım.

| Görünüm | Gördüğüm yanıt |
|---|---|
| Files | “The system cannot find the file specified. (os error 2)” |
| Git | “The directory name is invalid. (os error 267)” |
| Changes → Working tree | Aynı 267 hatası ve Refresh |

Klasörün artık diskte olmadığını doğruladım. Proje adına tıklamak yalnızca sohbet listesini genişletti. Geçerli projenin satırındaki küçük **+** ile yeni sohbet açınca üç panel de çalıştı. Git ve çalışma ağacının gösterdiği 560 dosya, izlenmeyen dosyalar tek tek sayıldığında Git ile uyuştu.

**Düzeltme ölçütü** — Sohbetin üstünde klasör adıyla “Bu klasöre ulaşılamıyor” gösterin. “Klasörü yeniden seç” ve “Projesiz devam et” yolları sunun. Dosyalar, Git ve değişiklikler aynı çözümü göstermeli. Teknik hata ayrıntıları ayrıca açılabilmeli.

### 3. Projeye bağlı görev örneği projesiz başlıyor

**Deneme** — Geçerli bir kod projesinden Scheduled tasks → Start from this example → Yesterday’s changes. Metin bu projenin dünden beri aldığı commitleri özetlemeyi istiyordu. “Runs in” alanında “No project (a chat without a folder)” seçiliydi. “Create task” etkindi. Projeyi listeden kendim seçebildim. Cancel ile çıktım ve listenin boş kaldığını doğruladım.

**Düzeltme ölçütü** — Proje isteyen örneklerde mevcut klasörü önerin. Klasör yoksa kullanıcı seçim yapana kadar gereken adımı belirtin. Genel amaçlı görevlerde projesiz seçim korunabilir. Bir görevin gerçekte nasıl sonuçlanacağını sınamadım.

### 4. “Bu proje” açıkken genel bağlantı ayarları aynı formda

**Deneme** — Settings → Agents & models → This project → AI Bridge. Bu proje seçiliyken profil, bağlantı adresi, API anahtarı ve model alanlarını gördüm. Alt açıklamalar adres, anahtar ve modelin tüm projelerde kullanıldığını söylüyordu. Üstteki sekmeye güvenerek bunları yalnızca bu proje için değiştirdiğimi sanabilirdim. Değerleri değiştirmedim.

**Düzeltme ölçütü** — Genel bağlantı kartını “Tüm projeleri etkiler” etiketiyle ayırın. Proje sekmesinde devralınan profili gösterip genel düzenlemeye açık bir bağlantı verin. Kullanıcı bir alanı düzenlemeden önce değişikliğin kapsamını görebilmeli.

## Gezinme sırasında tuttuğum diğer notlar

| Öncelik | İzlediğim yol ve takıldığım yer | Öneri ve tekrar kontrolü |
|---|---|---|
| Yüksek | 902 × 602 pencerede Ctrl+B → Araçlar, İzinler veya Görünüm. Kategori değişti, menü ekranın solunu kapatmayı sürdürdü. Başlık ve etiketleri okumak için her defasında Esc veya boş alana tıklama gerekti. | Dar pencerede kategori seçildiğinde çekmeceyi kapatıp odağı yeni başlığa taşıyın. Geniş pencerede sabit menü korunabilir. |
| Yüksek | Görünüm → Ayarlarda ara → “API anahtarı”. Sonuçlar arka planda değişti. Enter menüyü kapatmadı. Esc sonrasında anahtar alanının üstünde hâlâ “Görünüm” yazıyordu. Sorgu artık görünmüyordu. | Sonuçları çekmecede gösterin veya Enter ile sonuçlara geçin. Üstte sorgu, “Arama sonuçları” ve temizleme düğmesi kalmalı. |
| Yüksek | Team → Manage teams → New team → hiçbir şey yazmadan Back to teams. Boş listeye “New team” kartı eklendi. “General agent only” ve “No steps” yazıyordu. Oluşan kaydı ancak listeye dönünce fark ettim. | İlk kayda kadar taslak tutun veya “Ekip oluşturuldu · Geri al” gösterin. Boş formdan çıkmanın sonucu önceden belli olmalı. |
| Orta | Files → README.md → Notes → Files. Dosya ağacına döndüm, okuduğum dosya kapanmıştı. Canvas ve Preview üzerinden de aynı sonucu gördüm. | Aynı sohbet ve projede dosya seçimini, ağaç durumunu ve kaydırma konumunu koruyun. Farklı projeye taşımayın. |
| Orta | Board → Pull requests → Open Integrations settings. İlk görünen form Jira’ydı. Bitbucket alanları ekranın altında kaldı. Alt+Sol ile Board’a dönünce Issues seçildi. | Bitbucket kartına odaklanın. Geri dönüşte Pull requests seçili olmalı. |
| Orta | Ofis → Ayarları aç. Önce uyku, uzaktan erişim ve komut satırı ayarlarını gördüm. Sunucu alanı alt kenarda kesildi. Ayarlardaki “Sohbete dön” beni Ofis’e götürdü ve menü açık kaldı. | Sunucu alanını doğrudan gösterin. Dönüş hedefi Ofis ise “Ofis’e dön” veya “Geri” yazın. |
| Orta | Üç noktada Ayarlar’ı aradım. Bu menü panel ve sohbet işlemlerini içeriyor. Ayarlar’a sol alttaki profil adından ulaşabildim. Dar ekranda önce sol menüyü açmak gerekti. | Profilin yanında görünür bir ayar simgesi ve Ctrl+, ipucu gösterin. |
| Orta | Kod → Ortamlar satırındaki **+** klasör açıyor. Bir proje satırındaki **+** o klasörde sohbet açıyor. Üstteki “Yeni sohbet” üçüncü bir başlangıç noktası. Dar ekranda proje adı esas olarak sarı izin uyarısında gözüme çarptı. | “Klasör aç” ve “Bu projede sohbet başlat” eylemlerini ayırın. Etkin klasör sohbet başlığından her zaman seçilebilsin. |
| Orta | Yeni sohbet → rehber. Güncelleme bandı açıkken “New here? Open the guide” satırının altı mesaj alanına çok yakındı ve kısmen kesildi. Rehber açıldı. Dar görünümde geri oku yoktu. Alt+Sol çalıştı. | Rehber bağlantısını mesaj alanından ayırın. Rehber, Ekipler ve görev sayfalarına görünür geri yolu ekleyin. |
| Orta | MCP sunucuları → Sunucu ekle. İlk ekranda protokol tarihleri ve desteklenmeyen özellikler var. Formda HTTP adresini eklemek için JSON düzenlemek gerekiyor. “Herkese açık yapılandırma” ifadesi neyin paylaşılacağını belirsiz bırakıyor. | Önce kullanım amacı, ad ve adres alanlarını gösterin. JSON ve protokol uyumluluğunu gelişmiş bölüme alın. Bilgilerin nerede saklandığını açıklayın. |
| Düşük | “dil” araması Yanıt dili ve Arayüz dili ile birlikte bilgisayarı uyanık tutma, ekran kilidi ve güncelleme ayarlarını da getirdi. Bu açıklamalarda “kendiliğinden” sözcüğü geçiyor. | Başlık ve tam sözcük eşleşmelerini öne alın. Açıklama içindeki kısmi eşleşmeleri ayrı gösterin. |
| Düşük | Türkçede “Düzenleyici ve diff”, “Eklentiler ve hook’lar” ve “Defter görünümü” ile karşılaştım. Defter açıklaması hangi düzenin değişeceğini göstermiyordu. | “Değişiklikler (diff)” gibi açıklayıcı adlar ve görünüm için önce/sonra küçük resimleri kullanın. |

## Test kapsamı ve iyi çalışan kısımlar

**15 ayar kategorisinin tamamını açtım.** Aşağıdaki kontroller her seçeneğin kaydetme ve çalıştırma davranışını kapsamıyor.

| Kategoriler | Denediğim veya yerini doğruladığım işler |
|---|---|
| Ajanlar ve modeller · Araçlar · Sohbet · İzinler | Proje kapsamı, varsayılan ajan, profil, web araması, biçimlendirici, yanıt dili, gönderme tuşu, bildirimler ve onay kuralları. Yanıt dili ile arayüz dilinin ayrımı iki ekranda da anlaşılır. |
| Komutlar ve beceriler · Hafıza · Eklentiler ve hook’lar · MCP sunucuları | Komut klasörünün ve ekip yönetiminin yeri, sohbet ve proje hafızası başlıkları, eklentilerin hangi ajanlarda çalıştığı, sunucu formunu açma ve iptal. İptalden sonra sunucu eklenmedi. |
| Klavye kısayolları · Görünüm · Düzenleyici ve diff | Kısayol listesi, dil değişimi, tema önizlemeleri, yazı boyutu, dosya ve terminal uygulamaları, değişiklik görünümü. “koyu” araması doğrudan tema kartlarını buldu. |
| Entegrasyonlar · Kullanım · Cihazlar ve sistem · Hakkında ve tanılama | Jira ve Bitbucket kurulumu, jeton ve izleme başlıkları, Ofis sunucusu, cihaz erişimi, sürüm, güncelleme ve tanılama yolları. |

**Ayarlar dışındaki akışlar** — Kod ve projesiz Sohbet, klasör menüsü, rehberden bağlantı sihirbazı ve Esc ile çıkış, model listesi, komut menüsü, dosya seçimi, Ekipler / Ajanlar / Beceriler, zamanlama örneği, panonun iki sekmesi, Ofis / Mağaza / Karakter, Files / Notes / Canvas / Preview / Git / Changes ve profil menüsünü denedim. Ctrl+B yan menüyü açtı. Ctrl+Shift+K sohbet aramasına odaklandı. Model listesi yüklendi. Canvas ilk mesajı beklediğini, Notlar klasöre bağlı olduğunu açıkça anlattı. Zamanlama örneğinde saat dilinin ve salt okunur seçiminin görünmesi faydalıydı.

**Sınırlar** — Canlı mesaj veya dosya göndermedim. Terminal komutu, Git yazma işlemi, görev çalıştırma, bağlantı testi, oturum açma, izin değişikliği, kurulum ve güncelleme yapmadım. Ofis sunucusu ve pano kimlik bilgileri olmadığı için bunların bağlantı sonrası akışlarını görmedim. Sohbet aramasında sonuçları sınamadan önce Windows giriş erişimi kesildi. Bunu uygulama hatası olarak saymadım.

## İlk test sırasında kaynakta doğruladığım üç davranış

- [Dosya araması](../../webview/src/pages/ChatPage/ChatInput/hooks/useMention.ts) bağlı olmayan projelerin sonuçlarını daha sonra ekliyor. [Öneri listesi](../../webview/src/pages/ChatPage/ChatInput/MentionDropdown.tsx) grup başlıklarını ve bağlama alanını koşullu gösteriyor.
- [Zamanlama formu](../../webview/src/pages/ScheduledTasksPage/ScheduledTasksPage.tsx) klasörü `NO_FOLDER` ile başlatıyor. Örnek seçimi ad ile istemi dolduruyor. Geçerlilik denetimi klasör seçimine bakmıyor.
- [Ekipler sekmesi](../../webview/src/pages/TeamsPage/TeamsTab.tsx) önce ekip kaydını oluşturuyor, ardından düzenleyiciyi açıyor.

<a id="duzeltmeler"></a>

## Düzeltmelerin kontrolü

17 Aralık 2026 · Windows · Yerel 0.87.0 derlemesi

İlk dört başlık ve ardından gelen tablonun on iki satırı aynı sırayla numaralandırıldı. Üstteki gözlemler ilk testi anlatıyor. Aşağıdaki kontrollerde bileşen testleri, bellek içi sayfa geçmişi ve geçici klasörler kullanıldı.

| No. | Değişiklik | Kontrol |
|---|---|---|
| 1 | Dosya araması grup başlığı ve liste yüksekliği için baştan yer ayırıyor. Bağlama seçeneği başka projedeki satır seçilince açılıyor. | Yerel sonuçlar hem önce hem de en son gelecek şekilde sınandı. İlk grup ve dosya aynı kaldı. Başka projedeki satıra ilk tıklama bağlama işlemini başlatmadı. |
| 2 | Erişilemeyen klasörün yolunu ve iki çıkış yolunu sohbet, Dosyalar, Git ve çalışma ağacı gösteriyor. Sistem hatası ayrıntılardan açılıyor. | Rust testinde var olan ve bulunamayan klasör ayrıldı. Arayüzde uyarı, iki düğmenin olayları ve projeye özel önerilerin gizlenmesi sınandı. |
| 3 | Dünün değişiklikleri örneği etkin projeyi öneriyor. Proje seçilmediyse görev oluşturulamıyor. | Etkin proje, boş seçim, başka örneğe geçiş ve iptal sınandı. Gerçek görev kaydedilmedi. |
| 4 | Proje kapsamında yerleşik ajanın ortak profili salt okunur. Düzenleme bağlantısı genel kapsama geçiyor. | Profil adı gösterildi, düzenleme alanı gizlendi, bağlantıyla genel kapsama geçiş istendi. |
| 5 | Dar ekranda kategori seçimi çekmeceyi kapatıyor. | İzinler seçildiğinde sayfa yönlendirmesi, çekmecenin kapanması ve içerik odağı kontrol edildi. |
| 6 | Enter ve sonuçları göster düğmesi arama sonuçlarına geçiriyor. Başlıkta sorgu ve temizleme düğmesi kalıyor. | Enter sonrasında sonuç başlığı, odak ve temizleme sınandı. |
| 7 | Yeni ekip oluşturulmadan önce adını ve kaydın hemen yapılacağını gösteren onay isteniyor. | İptal sırasında kayıt isteği gönderilmedi. Onay sonrasında yalnızca seçilen adla oluşturma istendi. İlk denemedeki boş ekip silindi. |
| 8 | Aynı sohbet ve projede dosya görünümü korunuyor. Sohbet, klasör veya çalışma alanı değişirse görünüm sıfırlanıyor. | Dosyalar → Notlar → Dosyalar geçişinde aynı satır ekranda kaldı ve dosya ikinci kez okunmadı. |
| 9 | Pano, sekmesini adresinde saklıyor. Bağlantı kısayolları Jira veya Bitbucket kartını hedefliyor. | İki bağlantı hedefi ve Geri ile açılacak sekmenin adresi sınandı. |
| 10 | Ofis bağlantısı sunucu satırını hedefliyor. Sohbet dışından açılan ayarlarda Geri yazıyor. | Ofis → sunucu ayarı → Geri geçişi bellek içi yönlendiricide sınandı. |
| 11 | Profil yanında doğrudan Ayarlar düğmesi ve kısayol ipucu var. | Yan menü ve kullanıcı menüsü testlerinde yeni düğme ve mevcut menü birlikte kontrol edildi. |
| 12 | Klasör açma ve projede sohbet oluşturma eylemleri ayrıldı. Başlıktaki proje düğmesi yan menüyü açıyor. | Başlıkta yol, takma ad ve düğmenin yan menüyü açması kontrol edildi. |
| 13 | Rehber bağlantısı yukarı alındı. Rehber, ekipler, pano ve görevler sayfalarında geri oku var. | Dar görünümde geri düğmesinin önceki rotaya dönüşü ve rehber bağlantısı sınandı. |
| 14 | MCP için HTTP ve SSE adres alanı eklendi. JSON ve protokol ayrıntıları açılır bölümlerde. | Boş adres reddedildi. Adres düzenlemesinde mevcut üstbilgi başvuruları korundu. Test sunucusu çalıştırılmadı. |
| 15 | Kısa ayar sorguları sözcük başlangıçlarıyla eşleşiyor. | Türkçe “dil” sorgusu arayüz ve yanıt dili sonuçlarını korudu. Sistem ve güncelleme sonuçları elendi. |
| 16 | Türkçe menü adları açıldı. Klasik düzen ve Defter için iki küçük örnek eklendi. | Türkçe metinler kodda incelendi. Görünüm sayfasının çizimi bileşen testlerinde sınandı. |

### Otomatik test sonuçları

- WebView genel turunda 6.626 test geçti. Varsayılan turda atlanan 11 performans testi ayrıca etkinleştirildi ve tamamı geçti.
- Son hedefli turda 44 test geçti. Bu tur, genel turla örtüşen kontrollerin yanında Ofis ve pano dönüşleri ile yerel aramanın en son tamamlandığı durumu da içeriyor.
- Rust tarafında çalışma alanlarına ait 43 test geçti. TypeScript, ESLint, rustfmt ve Clippy kontrolleri geçti.

Windows x64 kurulum paketi üretildi ve çıktı kopyasının birebir aynı olduğu doğrulandı. İmzasız yerel paket kurulmadı ve yayımlanmadı. SHA-256 değeri `cb12039b294a693c09791bd6d96ea935876b3e70c5511c6fae5b8963f7a80237`.

**Sınırlar** — Masaüstü otomasyonu tekrar kullanılmadı. Piksel düzeyinde imleç konumu, kaydırma uzaklığı, dar pencerede kırpılma ve görsel örneklerin okunabilirliği gerçek pencerede yeniden ölçülmedi. Canlı hesap, sunucu veya model bağlantısı denenmedi.
