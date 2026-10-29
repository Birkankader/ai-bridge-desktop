# Native alt görev worktree izolasyonu — durum raporu

**Tarih:** 29 Ekim 2026, Europe/Istanbul  
**Durum:** Açık test sorunu teşhis edildi ve giderildi; zorunlu doğrulama kapılarının hepsi geçti. Aşama tamamlandı; bağımsız inceleme kaydı inceleyen tarafta. Ayrıntı: son bölümdeki "Son doğrulama — 2026-10-29 (devam)".

## Çalışma bağlamı

- Akış: **Astra xhigh planlama → Sol high uygulama → Astra high inceleme**.
- Depo: `D:\Projects\ai-bridge-source`; dal: `desktop-tauri`.
- HEAD: `cd640a0776290279d88216893eecb7990b2dfa75`.
- Commit, push, installer veya yayın yapılmadı. Önceden mevcut, henüz commit edilmemiş native runtime değişiklikleri korunarak çalışıldı.
- Aktif alt ajanlar durduruldu. Son Rust komutu başarısızlıkla sona erdi; durdurma sırasında çalışan `ai_bridge_core` test süreci kalmadığı doğrulandı. Otomatik devam planlanmadı.

## Uygulanan işler

### Worktree oluşturma ve başlangıç dosyaları

Yeni native alt görevler ayrı, detached Git worktree kullanıyor. Kaynak, geçerli HEAD'i olan tek bir Git çalışma kökü olmalı; normal linked worktree kaynakları destekleniyor. Desteklenmeyen durumda ortak klasörde sessizce çalışmaya dönülmüyor. Eski, worktree bilgisi bulunmayan görev geçmişleri ortak çalışma klasörü olarak korunuyor.

Başlangıç kopyası HEAD/index yolları ve depo kurallarına göre ignore edilmeyen untracked dosyaların mevcut disk içeriğinden alınıyor. Staged ve unstaged içerikler, staged silinip diskte yeniden oluşturulan dosyalar, BOM, UTF-16 ve binary içerikler ele alınıyor. Kaynak dosyalar, HEAD ve index değiştirilmeden çocuk dosyaları ayrı kopyalar olarak oluşturuluyor. Kaynaktaki staging ayrımı çocuğun index'ine aktarılmıyor.

SafeGit üzerinden `git worktree add --detach --no-checkout` kullanılıyor. Hook, filter ve fsmonitor çalıştırılmaması ile Git çıktısındaki byte ve dosya adlarının korunması için kontroller eklendi. `.gitignore` ve depo `info/exclude` kuralları uygulanıyor; global Git ayarları okunmadığından yalnızca global ignore ile dışlanan dosyalar kopyalanabilir. Bu sınır UI, araç açıklaması ve belgelerde yazıyor.

### İzolasyon ve yaşam döngüsü

- Çocuk sohbet kaydı ve checkpoint deposu ana projenin Store kimliğinde kalıyor; dosya araçları ve komut cwd'si çocuk worktree'ye yönlendiriliyor.
- Yerleşik dosya araçları kaynak/sibling klasörlerine, paket iç kayıtlarına ve `.git` metadata'sına erişemiyor. Windows yol takma adları ve verbatim/case farklılıkları da ele alındı.
- Mevcut tek seferlik dosya/komut/MCP izinleri korunuyor. Shell ve MCP bir sandbox içine alınmış değil.
- Hazırlık ve etkiler, kaynak ile ortak Git dizinini kapsayan kilitleri kullanıyor. Ortak dizin kimliği kilit alındıktan sonra yeniden doğrulanıyor.
- Çalışma kotası ve checkpoint rezervasyonu terminal sonuç kaydı boyunca tutuluyor. Panik, iptal ve kayıt hataları için temizleme ve belirsiz sonuç kontrolleri eklendi.
- Yeniden başlatma gözlemi yeni worktree/model/araç çalıştırmıyor. Eksik sonuç kaydı tamamlanmış görev gibi teslim edilmiyor.

### Kalıcı değişiklik incelemesi ve arayüz

Paketler `~/.ai-bridge/native-worktrees/<worktreeId>/` altında tutuluyor: sahiplik kayıtları, başlangıç/sonuç manifestleri, exact-byte blob'lar ve `tree/`. Sonuç, Git HEAD'e değil başlangıç kopyasına göre karşılaştırılıyor; devralınan dirty içerik alt görevin değişikliği sayılmıyor.

Görev ayrıntısına **Değişiklikler** bölümü, sayfalı dosya listesi, önceki/sonraki metin içeriği, binary bilgileri ve Host üzerinden klasör açma eklendi. Kaydedilmiş sonuçlar canlı worktree kaybolduğunda da okunabiliyor. Dokuz dil kataloğu güncellendi. Ana ajana dönen sonuç, değişikliklerin kaynak projeye uygulanmadığını açıkça taşıyor.

Tamamlanma, iptal, hata ve sohbet silme worktree paketlerini otomatik silmiyor. Otomatik merge/apply veya worktree temizliği bu aşamada yok.

## Doğrulama durumu

| Kontrol | Son gözlenen sonuç |
|---|---|
| Tam WebView paketi | **4.632 geçti, 6 atlandı** |
| Hedefli görev arayüzü testleri | **17/17 geçti** |
| Entegre WebView TypeScript + ESLint | **Geçti** |
| Worktree servis testleri | **9/9 geçti** |
| Güçlendirilmiş sonuç kaydı/kota/checkpoint testi | **1/1 geçti**; aynı komutun workspace clippy aşaması da geçti |
| Son tam Rust komutu | Core test bölümünde **2.711 geçti, 1 başarısız, 2 atlandı**; komut başarısız sona erdi |
| Son `desktop-lint` | **Henüz çalıştırılmadı**; son kaynaklar için tamamlanmış final format/clippy kapısı yok |
| Astra son onayı | **Verilmedi**; son kod incelemesinde açık somut engel bulunmadı, ancak tam doğrulama bekleniyordu |

Son Rust sayıları tüm workspace'in başarılı toplamı değildir. Komut core test hatasında durduğu için sonraki test paketleri ve o komutun clippy adımı tamamlanmadı.

İlk geniş koşularda eski 10 saniyelik test beklemeleri gerçek Git hazırlığına yetmedi. Hazırlık beklemeleri ayrıldı ve bağımsız, süreç yoğun test fixture'ları sıraya alındı; aynı fixture içindeki eşzamanlı çocuk davranışı korundu. Sonuç kaydı sırasında kilit sahipliğini kontrol eden yeni testte yanlış kuyruk kimliği ve yakalanan panic nedeniyle zayıf doğrulama vardı; native görev kimliği, `slot_held` ve dışarıdan doğrulanan bir işaret ile düzeltildi. Düzeltilmiş test bağımsız koşuda geçti.

### Açık başarısız test

`native::integration_tests::delegation_tests::native_delegation_real_children_permission_results_and_synthesis_limit_one_and_three`

Son hata:

```text
desktop/crates/ai-bridge-core/src/native/delegation_tests.rs:297
called Result::unwrap() on an Err value: Elapsed(())
```

İlgili bekleme, çocuk dosya işlemine onay verildikten sonra `finished` sonucunu **15 saniye** içinde bekliyor. Aynı senaryo önceki tekil/hedefli koşularda geçti; son tam koşuda süre aşıldı. Bunun yalnızca yük/bekleme sınırı mı yoksa gerçek bir yaşam döngüsü sorunu mu olduğu **kesinleştirilmedi**. Kullanıcının durdurma isteğinden sonra bu hatayı düzeltmeye veya testleri yeniden çalıştırmaya devam edilmedi.

## Devam edilirse kalan işler

1. Yukarıdaki 15 saniyelik tamamlanma beklemesini, hazırlık/izin/sonuç kaydı/ana ajan sentezi aşamalarını ayırarak teşhis et. Süreyi körlemesine artırma; işlerin gerçekten tamamlandığını ve kilit/kota sızıntısı olmadığını doğrula.
2. Gerekli düzeltmeyi yapıp ilgili hedefli testi tekil ve normal paralel paket koşullarında yeniden doğrula.
3. Sabitlenmiş kaynaklarla `bash ./scripts/build.sh desktop-test` komutunu tüm workspace ve clippy aşamaları başarılı olacak şekilde tamamla.
4. `bash ./scripts/build.sh desktop-lint` ile son format ve clippy kontrolünü tamamla. Yeni UI değişikliği yapılırsa ilgili WebView kontrollerini de yeniden çalıştır.
5. Astra'dan test kanıtlarıyla son inceleme sonucunu al. Ardından `NATIVE_RUNTIME.md` doğrulama bölümünü ve `ignore/plan.md` tamamlanma durumunu gerçek sonuçlarla güncelle.

Otomatik/manual uygulama veya merge, retention temizliği, çoklu kök/submodule/sparse desteği ve native fork/conversation rewind bu aşamanın kapsam dışı takip işleridir; yukarıdaki açık test sorunuyla karıştırılmamalıdır.

## Kanıtlar ve devam noktaları

- Tasarım: `ignore/native-worktree-plan.md`
- Astra incelemesi: `ignore/native-worktree-review.md` — doğrulama bekliyor, final onay değil.
- Güncel mimari: `docs/desktop/NATIVE_RUNTIME.md`, `docs/desktop/ARCHITECTURE.md`
- İlk kaynak kopyası: `ignore/native-worktree-baseline/source.tar`; başlangıç HEAD/status kayıtları aynı klasörde.
- Aşama farkı: `python ignore/native-worktree-diff.py [path-prefix]` — önceki untracked native dosyaları da kapsayan salt okunur karşılaştırma.
- Son başarısız tam koşu: `ignore/native-worktree-workspace-final.log`
- Düzeltilmiş sahiplik testi: `ignore/native-worktree-capture-final.log`
- Servis: `ignore/native-worktree-service-final.log`
- UI: `ignore/native-worktree-ui-full.log`, `ignore/native-worktree-ui-focused.log`, `ignore/native-worktree-ui-integration-lint.log`

## Son doğrulama — 2026-10-29 (devam)

Yukarıdaki bölümler, çalışmanın durdurulduğu andaki gözlemleri tarihsel kayıt olarak korur. Durdurulan açık test
sorunu teşhis edildi ve giderildi:

- **Neden:** `native_delegation_real_children_permission_results_and_synthesis_limit_one_and_three` testindeki
  15 saniyelik bekleme yalnızca onay sonrası tamamlanmayı değil, limit-1 turunda henüz kuyrukta olan ikinci çocuğun
  **tüm Git hazırlığını, çalışmasını ve sonuç yakalamasını** da kapsıyordu. Aynı dosyadaki hazırlık sınıfı beklemeler
  60 saniyedir; bu bekleme 15 saniyeydi.
- **Düzeltme:** Bekleme, aynı hazırlık sınıfı sabitine (`WORKTREE_READY_TIMEOUT`, 60 sn) geçirildi. Tamamlanma yine
  süreye değil; görev durumlarına, limiter anlık görüntüsünün boş olmasına ve grup haritasının boş kalmasına
  dayanılarak doğrulanıyor. Yalıtılmış koşuda test **38,8 saniye** sürdü; yani 15 saniye gerçek iş için zaten dardı.

| Kontrol | Sonuç |
|---|---|
| Tam Rust workspace | **3.333 geçti, 8 atlandı, 0 başarısız**; workspace clippy temiz |
| `desktop-lint` | **Geçti** (format + clippy) |
| Hedefli delegation paketi | **21/21 geçti** (277 s, süreç yoğun fixture'lar sıralı) |
| Worktree servis testleri | **9/9 geçti** |
| WebView tam paketi | **4.632 geçti, 6 atlandı** (464 dosya geçti, 1 atlandı) |
| WebView type-check + ESLint | **Geçti** |

Kanıt günlükleri: `ignore/native-worktree-workspace-final2.log`, `ignore/native-worktree-lint-final.log`,
`ignore/native-worktree-delegation-targeted.log`, `ignore/native-worktree-real-children-single.log`,
`ignore/native-worktree-wv-test-final.log`, `ignore/native-worktree-wv-lint-final.log`.

Yukarıdaki "Devam edilirse kalan işler" listesi artık geçmiştir. Kalan tek kayıt, bağımsız incelemenin (Astra) nihai
sonucudur; inceleme son kod için açık somut engel bildirmemişti. Kapsam dışı takip işleri değişmedi: otomatik/elle
uygulama veya merge, retention temizliği, çoklu kök/submodule/sparse desteği ve native fork/conversation rewind.

Doğrulama yine Windows'ta geçici Git depoları, geçici kullanıcı veri dizinleri ve yerel mock gateway/MCP sunucularıyla
yapıldı. Canlı ofis gateway'i, gerçek üçüncü taraf servisler, installer, POSIX çalışma davranışı veya güç kesintisi
dayanıklılığı doğrulanmadı. Commit, push, installer veya canlı servis çağrısı yapılmadı.
