# AI Bridge güncelleme dağıtımı

Güncelleme deposu: `https://birkankader.com/plugins/ai-bridge/updatePlugins.xml`.
Güncel sürüm: `0.11`. AI Bridge 0.1 sürümüyle kendi plugin ID'sine (`com.birkankader.ai-bridge`) geçti ve sürüm numaraları 0.1'den yeniden başladı.
0.39 ve önceki derlemeler başka bir plugin ID kullandığından bu depodan yerinde güncellenmez; kullanıcılar AI Bridge'i kurup eski eklentiyi kaldırmalıdır.

## Kullanıcının bir kez yapacağı ayar

1. IntelliJ → Settings → Plugins → dişli → Manage Plugin Repositories.
2. Yukarıdaki XML adresini ekleyin.
3. Plugins → dişli → Update Plugins Automatically seçeneğini açın. Bu seçenek
   IDE sürümünde yoksa IntelliJ'in sunduğu Update düğmesini kullanın.
4. Otomatik indirilen güncellemeler sonraki IDE yeniden başlatmasında uygulanır.

Diskten yüklenmiş AI Bridge de aynı plugin ID sayesinde bu depodan güncellenebilir.
Kurulu sürüm ile depodaki sürüm aynıysa güncelleme gösterilmez.

## Yeni sürüm hazırlama ve yayınlama

Python 3.11+, Git, JDK 17 ve projenin mevcut derleme araçları gerekir. Python sırasıyla `python3`, `python` ve `py -3`
olarak aranır (`scripts/resolve-python.sh`). Gradle, `gradle/gradle-daemon-jvm.properties` sayesinde yerelde kurulu
JDK 17'yi kendisi seçer; macOS'ta `JAVA_HOME` belirtilmemişse kurulu JDK 17 ve IDE'lerle gelen JBR (17 veya üstü) aranır. Web sitesi
için `Birkankader/personel-website` deposunun tam bir yerel kopyasını kullanın.

Önce `gradle.properties` içindeki `pluginVersion` değerini artırın ve
`build.gradle.kts` içindeki sürüm notlarını güncelleyin. Her farklı paket yeni
bir sürüm numarası almalıdır; yalnızca ZIP'in adını değiştirmek yeterli değildir.

```sh
# Derle, Plugin Verifier çalıştır, kaynak ZIP'ini ve güncelleme deposunu hazırla.
bash ./scripts/build.sh release-site /absolute/path/to/personel-website

# Aynı işlemleri yap; yalnızca public/plugins/ai-bridge değişikliklerini commit edip
# sitenin main dalına gönder. Mevcut Netlify Git bağlantısı yayını başlatır.
bash ./scripts/build.sh release-site /absolute/path/to/personel-website --publish
```

`--publish` canlı siteyi günceller. Web sitesi checkout'u `origin/main` ile aynı
commit'te olmalı ve güncelleme klasörü dışında değişiklik içermemelidir.
Netlify'ın tamamlanmasını ve XML/ZIP adreslerini ayrıca doğrulayın; başarılı
`git push`, başarılı Netlify yayını anlamına gelmez.

Yayın dosyaları sitenin kaynak deposuna işlendiği için sonraki web sitesi
yayınlarında da korunur. Mevcut Netlify derlemesi siteyi, API işlevlerini,
yönlendirmeleri ve ortam ayarlarını birlikte kullanır. Yalnızca eklenti
klasörünü Netlify'a sitenin tamamıymış gibi yüklemeyin.

## Dosyalar ve doğrulama

`plugin_repository.py`, plugin kimliği, sürümü ve IDE uyumluluğunu ZIP içindeki
gerçek `META-INF/plugin.xml` dosyasından okur. Kurulum ve kaynak ZIP'lerinin
SHA-256 değerlerini üretir; eski sürüme veya aynı sürümde farklı dosyaya geçişi
reddeder. Önceki sürüm dosyalarını korur. Kaynak ZIP'inin sürüm eşleşmesi kontrol
edilir; kaynak ile binary eşleşmesini sağlamak için yukarıdaki derleme akışını
kullanın.

```sh
bash ./scripts/build.sh update-repo-test
```

Her yayın için farklı ve artan bir sürüm numarası verin. Eski plugin ID'li
0.39 ve önceki sürümlerin dosyaları sitede `public/plugins/` altındaki kendi
klasörlerinde değişmeden kalır; eski depo adresi de birleşik listeyi sunmaya devam eder.

Belgeler: [JetBrains özel depo](https://plugins.jetbrains.com/docs/intellij/custom-plugin-repository.html),
[IntelliJ güncellemeleri](https://www.jetbrains.com/help/idea/managing-plugins.html#update-plugins-automatically).
