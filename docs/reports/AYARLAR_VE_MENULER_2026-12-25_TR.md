# Ayarlar neden şişti, aranan neden bulunmuyordu?

25 Aralık 2026 · Windows · AI Bridge 0.101.0 kaynağı · Klasik ve Defter görünümü · Türkçe ve İngilizce

**Asıl sorun ayar sayısı değil, yerleri, adları ve aramaydı.** İnsanların kendi sözleriyle yazdığı 244 aramanın yalnızca 19'unda doğru ayar ilk sıradaydı. Şimdi 169'unda ilk sırada. Hiçbir ayar kaldırılmadı: 16 sayfa 14'e indi, sayfalar içindekine göre adlandırıldı, az değişen ayarlar kapalı bir kutuya girdi.

## Nasıl denedim?

- **Ekran:** Ayarların, menülerin ve sohbet ekranının görüntüsünü sahte veriyle aldım: 1280 ve 900 piksel genişlikte, açık ve koyu temada, iki görünümde.
- **Arama:** Uygulamayı görmeyen üç tür kullanıcıdan (yeni başlayan, yönetici, başka araçtan gelen) aradığı şeyi yazmasını istedim. Yazılanların üçte biri baştan ayrıldı. Arama sözcükleri bu ayrılanlar görülmeden yazıldı, ölçüm yalnızca onlarla yapıldı.
- **Yerler:** Yalnızca adları gören okurlara "bunu nerede ararsın?" diye sordum. Aynı soruları eski ve yeni menüye ayrı ayrı yönelttim.
- **Bulgular:** Her bulguyu, onu yazmayan biri çalışan uygulamada çürütmeye çalıştı. Yalnızca ayakta kalanlar düzeltildi.
- **Düzeltmeler:** Biten değişiklikleri iki tur yeni okurlar inceledi. İlk turda 26, ikinci turda 20 kusur buldular; hepsi düzeltildi.

Okurlar da gözden geçirenler de yapay zekâ ajanlarıydı. Sayılar iki sürümü karşılaştırmak içindir, gerçek kullanıcıların başarı oranı olarak okunmamalı.

## 1. Aranan ayar yazınca çıkmıyordu

**Deneme:** Ayrılmış aramalar eski ve yeni sürümün ayar aramasına girildi. Örnekler:

| Yazılan | Aranan ayar | Önce | Şimdi |
|---|---|---|---|
| "yazılar çok küçük" | Yazı boyutu | hiçbir sonuç | 1. sırada |
| "bilgisayarım çok kasıyor" | Düşük kaynak modu | hiçbir sonuç | 1. sırada |
| "sürekli onay vermekten bıktım" | Araç onayları | hiçbir sonuç | 1. sırada |
| "dark mode" | Renk teması | hiçbir sonuç | 1. sırada |
| "mobilden bağlan" | Başka bir cihazdan erişim | hiçbir sonuç | 1. sırada |
| "iş bitince ötsün haberim olsun" | Bildirim sesi | hiçbir sonuç | 1. sırada |
| "hangi sürümü kullanıyorum" | Sürüm ve güncelleme | hiçbir sonuç | 1. sırada |
| "türkçe cevap" | Yanıt dili | hiçbir sonuç | 1. sırada |

Eski arama yazılan her sözü adda, açıklamada ya da birkaç anahtar sözcükte aynen arıyordu. Sözlerden biri tutmayınca liste boş kalıyordu.

**Yapılan:** Arama artık Türkçe ekleri, aksansız yazımı ve iki dili birden tanıyor. Tam eşleşme yoksa en yakınları gösteriyor ve bunu söylüyor. Her ayara, insanların onun için kullandığı sözler eklendi. Komut paleti (Ctrl+K) ve Rehber de aynı aramayı kullanıyor.

**Düzeltme ölçütü:** Ayrılmış aramalarda doğru ayar ilk sırada: önce 244'te 19 (%8), şimdi 244'te 169 (%69). İlk üçte: 197 (%81).

## 2. Sayfa adları içindekini söylemiyordu

**Deneme:** Okurlar yalnızca menüyü gördü ve 158 isteğin her biri için bir sayfa seçti.

| | Eski menü | Yeni menü |
|---|---|---|
| Sayfa sayısı | 16 | 14 |
| İlk seçimde doğru sayfa | 474 seçimin 351'i (%74) | 382'si (%81) |
| Seçilen sayfada ya da altındaki bağlantıda | 351 (%74) | 444 (%94) |

İlk ölçümde yeni menü 373 (%79) ve 417 (%88) aldı. Okurların hep başka sayfada aradığı birkaç ayarı bunun üzerine taşıdım ya da oraya bağlantı koydum; tablodaki sayılar aynı yanıtların son yerlere göre hesabıdır.

Eskiden Ofis "Cihazlar ve sistem"de, güncelleme "Hakkında ve tanılama"da, bildirim sesi hiçbir adda geçmeden "Sohbet"teydi. "Düzenleyici ve değişiklikler (diff)" üç satırlık bir sayfaydı.

**Yapılan:** Yeni adlar ve yerler:

| Eskiden | Şimdi |
|---|---|
| Sohbet | Sohbet ve bildirimler |
| Araçlar, MCP sunucuları (iki sayfa) | Araçlar ve MCP sunucuları |
| Entegrasyonlar | Jira, Bitbucket ve Ofis |
| Cihazlar ve sistem | Bilgisayar ve uzaktan erişim |
| Hakkında ve tanılama | Güncelleme ve hakkında |
| Düzenleyici ve değişiklikler (diff) | Kalktı. Üç satırı ilgili sayfalara gitti |

Sayfanın altındaki **İlgili ayarlar**, insanların orada aradığı ama başka sayfada duran ayarlara götürüyor. Eski bağlantılar yeni sayfaları açıyor.

## 3. Tek sayfada üç ekran dolusu ayar vardı

**Deneme:** Her sayfanın boyu 1280×860 pencerede ölçüldü. Bir ekran, kaydırmadan görünen alandır.

| Sayfa | Önce | Şimdi |
|---|---|---|
| Eklentiler ve otomasyonlar (hooks) | 3,8 ekran | 2,1 ekran |
| Sesle kontrol | 3,2 ekran | 1,8 ekran |
| Ajanlar ve modeller | 2,7 ekran | 2,3 ekran |
| Araçlar ve MCP sunucuları | 2,3 ekran, iki sayfada | 1,6 ekran |
| Güncelleme ve hakkında | 2,1 ekran | 1 ekran |
| Görünüm | 1,4 ekran | 1 ekran |
| İzinler | 1,8 ekran | 1,8 ekran |
| Bütün sayfalar | 26,1 ekran, 16 sayfada | 20,3 ekran, 14 sayfada |

Dört sayfa 0,2-0,3 ekran uzadı, çünkü başka sayfaların satırlarını aldılar: Sohbet ve bildirimler, Klavye kısayolları, Jira, Bitbucket ve Ofis, Bilgisayar ve uzaktan erişim. Komutlar, Hafıza ve Kullanım bir ekrandı, öyle kaldı.

**Yapılan:** Eklenti satırı adını, durumunu ve anahtarını gösteriyor, içindekiler tek kapalı satırda. Az değişen ayarlar **Gelişmiş** kutusunda ve kutu, kapalıyken de içindekilerin adını söylüyor. "Bu proje" sekmesi yalnızca projeye özel ayarlanabilenleri gösteriyor. Eskiden bütün ayarlar kilitli hâlde duruyordu.

**Düzeltme ölçütü:** En çok 14 sayfa; bir sayfada en çok 13 görünür satır ve 3 büyük kutu. Bunu aşan bir ekleme testte kalıyor, yani sayfalar bir daha sessizce uzayamaz.

## 4. Bazı ayarlar söylediğini yapmıyordu

| Ayar | Sorun | Şimdi |
|---|---|---|
| Başlangıç modu (İzinler) | Yerleşik ajana etkisi yoktu, bunu söylemiyordu | Adı "Harici ajanların başlangıç modu" |
| Araç onayları | Varsayılan mod bu kartları hiç göstermiyor, sayfa söylemiyordu | Kutunun açıklaması bunu söylüyor |
| Okunmayacak dosyalar | Boş kutuda `.env` örneği dolu ayar gibi görünüyordu | "Liste boş, örn. …" yazıyor |
| `.gitignore` anahtarı (Sohbet) | AI Bridge'in @ listesini değiştirir gibi görünüyordu, oysa yalnızca terminaldeki Claude Code'u etkiliyor | Claude Code sekmesinde; kimin listesini değiştirdiğini adında söylüyor |
| Telefondan bağlanma | Adımları izleyen, yalnızca bu bilgisayarda açılan bir adrese varıyordu | Sayfa bunu söylüyor ve hangi adresin seçileceğini gösteriyor |
| Bazı hata satırları (Ayarlar, Ofis ve cihaz eşleme sayfasında 21 yer) | Kırmızı değil, sıradan metin rengindeydi | Kırmızı; bir test aynı hatayı yakalıyor |
| "Bu proje"deki anahtar ve listeler | Projenin kendi değeri mi, genel değer mi belli değildi; bir kez değiştirilen anahtar genel değere dönemiyordu | Geçerli değeri yazıyor ("Tüm projelerdeki gibi: Koyu") ve ona geri dönülebiliyor |
| Model değişikliklerini varsayılana da uygula | "Bu proje"de boş yere kilitliydi | Açık |

## 5. Menülerde aynı şey birkaç yerdeydi

**Deneme:** Okurlar pencerenin bütün menülerini ad olarak gördü ve 19 günlük iş için nereye tıklayacaklarını söyledi. İlk tıkta doğru yer: önce 57 denemenin 50'si, şimdi 57'si. Eski menüde yanılanlar pull request'i Git'te, dosyaları eski hâline döndürmeyi Değişiklikler'de aradı.

| Yer | Önce | Şimdi |
|---|---|---|
| Sohbetin ⋮ menüsü | Başlıksız 16 satır, 7'si yandaki sekmelerin aynısı | 3 başlık altında 9 satır |
| Kullanıcı menüsü | 7 satır, ikisi çoğu yerde gri; "Arka plan görevleri" yerleşik ajanda hiçbir şey açmıyordu | Ayarlar, Rehber, yenilikler; altında açık sohbetin alt görevleri ve varsa zamanlanmış mesajları |
| Mesaj kutusunda "/" | İlk dokuz satırda tek komut yoktu | Komutlar başta |
| Arşivlenen sohbet | Silinmiş gibi kayboluyordu | "Arşivlendi · Geri al"; süzgeç menüsünde arşiv satırı |
| Sohbet araması | Yalnızca bu projede arıyor, "sohbet yok" diyordu; sohbetlerin içinde ilk 30 sonuçta duruyor, en yenisi sona kalabiliyordu | "Tüm projelerde ara" satırı; yerleşik ajanda en son kullanılan sohbet başta, "Daha fazla göster" sonuna kadar gidiyor |
| Aramada bulunan satır | "izin" yazınca "İzin" bulunmuyordu; bulunan satıra basınca sohbet sonundan açılıyordu | Türkçe harfler fark etmiyor; sohbet, bulunan mesajda açılıyor |
| Projenin adını aramak | Proje çıkıyor, altında tek sohbet görünmüyordu | Projenin bütün sohbetleri listeleniyor |
| Sohbet süzgeci | Açık unutulunca dolu ortamlar da "Henüz sohbet yok" diyordu | Listenin üstünde "Yalnızca diğer ajanların sohbetleri · Tümünü göster"; boş ortam neden boş olduğunu söylüyor |
| Sabitlenen sohbet | Yalnızca açılıp kaldırılabiliyordu; adı değiştirilemiyor, arşivlenemiyor, silinemiyordu | Her sohbetle aynı satır ve aynı ⋯ menüsü |
| Komut paleti (Ctrl+K), boşken | 50 satırda kesiliyor, son sohbetler hiç görünmüyordu | Son sohbetler listede |

## 6. Aynı söz iki ayrı şeydi

| Eskiden | Şimdi | Neden |
|---|---|---|
| Ajanlar (yardımcılar) | Alt ajanlar | "Ajan" sohbeti yürüten programın adı |
| Pano | Jira ve PR'lar | İçinde pull request'ler de var, adı söylemiyordu |
| Görev panosu | Alt görevler | Beş ayrı şeye "görev" deniyordu |
| Kaynaklar ve görevler | Çalışan sohbetler ve kaynaklar | |
| Çalışma alanı / ortam / proje | Ortam | Aynı pencerede üçü birden geçiyordu |
| Planla / zamanla | Zamanla | |

## 7. Dar pencerede yol kayboluyordu

**Deneme:** Pencere 900 piksele, yani dizüstü ekranının yarısına getirildi.

Kenar çubuğu tek simgeye iniyor, yan panel kendi açık sekmesini kesiyordu. Çark, sayfa listesini gösterecekken kapatıyordu. Artık 900 pikselde çubuk yerinde duruyor, panele yer kalmayınca çekmeceye dönüşüyor ve açık sekme her zaman görünüyor.

## 8. Yol üstünde çıkan hatalar

- **Sohbet silme**, aynı klasörde başka bir sohbet çalışırken reddediliyordu ve silinemeyen sohbet bir daha mesaj almıyordu. Artık o sırada da siliniyor; silme reddedilirse sohbet eskisi gibi kullanılıyor.
- **Sohbet listesi yüklenemeyince** "sohbet yok" yazıyordu, sohbetler silinmiş sanılıyordu. Artık "Sohbetler yüklenemedi" yazıyor.
- **Koyu temada seçili sekme** zeminiyle aynı renkteydi. "Tüm projeler" mi, "Bu proje" mi seçili, belli olmuyordu.
- **Klavyeyle değiştirilen anahtar ve listeler** kaydederken odağı kaybediyordu, sonraki tuş sayfayı kaydırıyordu.
- **Bağlantı testinin hatası** başarılı sonuçla aynı gri yazıydı. Artık kırmızı ve ekran okuyucuya da bildiriliyor.
- **Mod ve model menüleri** açılınca klavyeyi almıyor, ok tuşları da çalışmıyordu; model menüsünde ilk satır 39 Tab uzaktaydı. Seçimden sonra yazılan ilk sözcük de kayboluyordu. Artık oklar çalışıyor ve seçince klavye mesaj kutusuna dönüyor.
- **Açık menünün düğmesine yeniden basınca** menü kapanıp aynı anda yeniden açılıyordu: sohbet satırında, ortamda, süzgeçte, **Ortam ekle**'de ve mesaj kutusunun ek ve model düğmelerinde. Artık kapanıyor.
- **Yarım kalan zamanlanmış görev** başka sayfaya geçince siliniyordu, bir örneğe basmak da yazılanı sormadan değiştiriyordu. Artık form duruyor, örnek önce soruyor ve **Kaydet** yalnızca değiştirilen alanları yazıyor.
- **Vazgeçilen pencere** arkada çalışmaya devam ediyordu: Jira işinden sohbet başlatmaktan vazgeçince yine de yeni sohbete geçiliyordu. Artık geçilmiyor; klasör o arada başka dala alındıysa uygulama bunu söylüyor.
- **Sabitlenen sohbet**, Sohbet ile Kod arasında geçerken yanlış klasörle hatırlanabiliyor, tıklayınca başka yerde açılıyordu. Artık kendi klasöründe açılıyor.
- **Parola isteyen kart**, mesaj yazılırken gelirse klavyeyi alıyordu: harfler görünmeden parola kutusuna gidiyor, Enter bunları parola diye gönderiyordu. Artık klavye mesajda kalıyor.
- **Onay bekleyen kart**, açık menü ya da sohbet içi arama kapanınca klavyeyi alamıyordu: **1** ya da **Enter** boş mesaj kutusuna gidiyordu. Artık kutuda yazı yoksa klavye karta geçiyor.
- **Arka plan görevleri ve zamanlanmış mesajlar panelleri** pencerenin düğmelerini örtüyordu; panelin çarpısı, pencereyi kapatan düğmenin tam üstündeydi. Artık başlık çubuğunun altında açılıyorlar.

## Sizin kararınıza kalanlar

Bunları değiştirmedim, çünkü ürün kararı:

1. **Yerleşik ajanın yeni sohbetleri "İzinleri atla" ile başlıyor.** Araç onayları bu yüzden çoğu kişide hiç görünmüyor. İsterseniz varsayılan "Sor" olabilir.
2. **Sohbette seçilen mod, sohbetten çıkınca unutuluyor.** Geri dönen kişi sohbeti yine varsayılan modda buluyor.
3. **"Ortamlar" başlığı.** Tek klasörle çalışanlar için "Projeler" daha tanıdık.
4. **Sesle kontrol kenar çubuğunda.** Her gün kullanılmıyorsa kullanıcı menüsüne taşınabilir.

## Açık kalan küçük işler

- Çekirdekten gelen hata nedenleri Türkçe ekranda da İngilizce.
- Onay kartı, soruyu hangi kuralın sordurduğunu söylemiyor.
- Bir kart klavyeyle yanıtlanınca klavye mesaj kutusuna değil sayfaya dönüyor.
- Dar pencerede çekmece açıkken "Arşivlendi" iletisindeki **Geri al**'a klavyeyle ulaşılamıyor.
- 1280 pikselde kenar çubuğu, yan panel ve alt görevler birlikte açılınca yan panel 272 piksele iniyor.
