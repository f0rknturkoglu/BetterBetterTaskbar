# Elle Test Listesi

Bu dosyada sadece **henüz denenmemiş** maddeler var; denenip çalışanlar silindi. Eski `özellikler.md` buraya
birleştirildi. Widget'ların tek tek kontrolü ayrı dosyada: **[`widgets.md`](widgets.md)**.

Her madde: **ne yapacaksın → ne olmalı**. Sorun görürsen maddenin altına not düş; çalışıyorsa maddeyi sil.

Hızlı komutlar:
```powershell
.\target\release\bettertaskbar.exe --restart   # Çalışan örneği kapatıp yeniden başlat
.\target\release\bettertaskbar.exe --settings  # Doğrudan Ayarlar ile aç
.\target\release\bettertaskbar.exe --restore   # Acil durum: Windows görev çubuğunu geri getir
.\target\release\bettertaskbar.exe --health    # Sağlık kontrolü
```

---

## 1. Üst bar (yeni)

Önce Ayarlar → **Top Bar** → üst barı aç.

### Menüler
- [ ] **Sistem menüsü:** Soldaki düğmeye tıkla → Bu PC Hakkında, Sistem Ayarları, BetterTaskbar Ayarları, Zorla Kapat. Her biri doğru yeri açar. "Zorla Kapat" aktif uygulamanın adını gösterir ve onu kapatır.
- [ ] **Windows Başlat seçeneği:** Ayarlar → "Top bar left button" → Windows Start → sol düğme Başlat menüsünü açar.
- [ ] **Uygulama adı ve ikonu:** Başka bir pencereye geç → üst bardaki ad ve ikon hemen değişir. Ad dosya adı değil okunaklı ad (`VS Code`, `Chrome`). Masaüstündeyken "Masaüstü" yazar.
- [ ] **Window menüsü:** Küçült, Büyüt/Geri yükle, Ortala, Kapat aktif pencereye uygulanır. Pencere yokken menü "Aktif pencere yok" gösterir.
- [ ] **View menüsü:** Görev Görünümü, önceki/sonraki/yeni masaüstü çalışır. Always Awake açılıp kapanır ve işareti doğru gösterir.
- [ ] **Menüleri kapatma:** "Top bar Window & View menus" kapalıyken Window/View menüleri görünmez.

### Widget yerleşimi
- [ ] **Bölge değiştirme:** Ayarlar → Top Bar → widget listesinde bir widget'a tıkla → sırayla Sağ → Orta → Sol → Kapalı. Üst bar her tıklamada anında güncellenir.
- [ ] **Kalıcılık:** Yerleşimi değiştir, uygulamayı `--restart` ile yeniden başlat → yerleşim aynı kalır.
- [ ] **Saat konumu:** "Top bar clock position" → Center → saat ortaya geçer; Right → sağa döner.
- [ ] **Widget tasarımları:** Üst bara Sistem, Ağ hızı, Sanal masaüstleri, Klavye dili, Pil ve bir AI widget'ı ekle → canlı veride değerler değişirken bar titremez, yazılar kesilmez. Mikrofon, Bildirimler, Ekran görüntüsü gibi düğmeler sadece ikon olarak görünür ve tıklanınca eskisi gibi çalışır.
- [ ] **Sağ tıkla widget ekleme:** Üst bara sağ tık → Widgets → bir widget seç → üst bara eklenir (alttaki dock değişmez). Widget'a sağ tık → "Remove widget" → üst bardan kalkar.
- [ ] **Çok widget:** Üst bara 12+ widget ekle → bar kaymaz; sığmayınca widget'lar sadeleşir, en sonda soldakiler gizlenir. Saat hiç kesilmez.
- [ ] **Aç/kapa ayarları:** Arama, tray, Hızlı Ayarlar ve uygulama ikonu ayarları tek tek kapatılınca o öğe kaybolur, kalanlar boşluk bırakmadan yerleşir.

### Yüzey ve tam ekran
- [ ] **Malzeme:** Glass / Solid / Clear / Liquid Glass ve opaklık kaydırıcısı üst bara uygulanır; alttaki dock'u etkilemez.
- [ ] **Uyarlanır yüzey:** Masaüstü boşken bar daha açık ve şeffaf; bir pencereyi büyütünce bar netleşir.
- [ ] **Tam ekran:** Bir videoyu tam ekran yap → üst bar gizlenir. Fareyi en üst kenarda bekle → bar kayarak gelir; fareyi çekince tekrar gizlenir.
- [ ] **Tam ekranda menü açıkken:** Tam ekranda bar göründüğünde bir menü aç → menü açıkken bar kaybolmaz.
- [ ] **Çentik:** "Merge Dynamic Island as notch" açıkken Dynamic Island barın ortasına çentik gibi oturur; kapatınca eski yerine döner.

### Tray ve etkileşimler
- [ ] **Katlanabilir tray:** Oka tıkla → sabitlenmiş tray ikonları gizlenir/görünür.
- [ ] **Durum etiketleri:** Focus, Gece Işığı veya mikrofon sessizi açıkken üst barda küçük etiket çıkar; etikete tıklayınca o özellik kapanır.
- [ ] **Çift tık:** Üst barın boş yerine çift tıkla → aktif pencere büyür; tekrar çift tıkla → geri gelir.
- [ ] **Tekerlek:** Boş yerde tekerlek çevir → ses değişir (ses OSD'si çıkar). Ayardan Switch Desktop / Brightness / Off seçeneklerini de dene.
- [ ] **Flyout'lar barın altında:** Üst bardaki ses, medya ve tray düğmelerine tıkla → pencereler barın **altında** açılır ve aşağı doğru kayar. Alttaki dock'tan açılınca eskisi gibi yukarı açılır.
- [ ] **Alt dock widget'ları:** Üst bar açıkken alttaki dock'un widget'ları ve tray'i yerinde kalır. "Move bottom dock widgets to top bar" açılınca alttan kalkar.

### Genel
- [ ] **Türkçe:** Dil Türkçeyken üst bar menüleri ve Top Bar ayar sayfası tamamen Türkçe.
- [ ] **İki monitör:** Üst bar her monitörde doğru yerde; menüler ve flyout'lar tıklanan monitörde açılır.
- [ ] **DPI:** %125 ve %150 ölçekte bar yüksekliği, ikonlar ve menüler doğru boyutta.

---

## 2. Son turlarda eklenenler / düzeltilenler

- [ ] **Genel tepki hızı:** Dock'taki tıklamalar (ses widget'ı → mikser, widget kartları, menü komutları) anında işlenir. Mikser, ses OSD'si, kilit tuşu bildirimi ve Up Next çabuk gelir.
- [ ] **Mikser anlık:** Mikserde / ses widget'ında tekerlek çevir → çubuk ve yüzde gecikmesiz değişir.
- [ ] **Uygulama sesi:** Mikserde bir uygulama satırında tekerlek → o uygulamanın sesi de algısal adımlarla değişir.
- [ ] **Ses OSD anlık:** Ses tuşları → OSD tuşa basar basmaz görünür, değer hemen güncellenir.
- [ ] **Win+1..0:** Win+1 → dock'taki 1. uygulama öne gelir (açık değilse açılır), tekrar Win+1 → küçülür. Sıra dock'ta gördüğün sırayla aynı. Başlat menüsü **açılmaz**.
- [ ] **App sağ tık menüsü:** Uygulama ikonuna (veya iki ikon arasındaki boşluğa) sağ tık → en üstte uygulamanın adı yazan, sadece o uygulamaya ait menü açılır. Dock ayarları boş alana sağ tıkla açılır.
- [ ] **Medya akışı:** Medya widget'ına tıkla → kontroller açılır. Düğme olmayan yere (kapak, şarkı adı) tıkla → çalan uygulama öne gelir, kontroller kapanır. Widget'a sağ tık → "Open player" doğrudan uygulamaya gider.
- [ ] **Medya kontrolleri hızlı kapanır:** Medya flyout'unun üstüne gel, sonra fareyi çek → ~0.5 sn içinde kapanır.
- [ ] **Tray uygulamaları:** ^ tray popup'ında bir uygulamaya tıkla → penceresi öne gelir; zaten öndeyse küçülür. Sadece tray'de duran uygulamalarda pencere açılır.
- [ ] **Timer sesi:** `timer 1` → bitince Windows alarm sesi (Alarm01) ve "Timer finished" bildirimi. Windows ses düzeni "Ses yok" olsa bile çalar.
- [ ] **Kart renkleri:** Dark ve Light temada hava durumu / sistem / saat / depolama / to-do kartları, medya kontrolleri, mikser ve tray popup'ı dock ile aynı tonda.
- [ ] **Açılır liste arka planı:** Dark temada Ayarlar → Interface font listesi koyu ve okunaklı.
- [ ] **Widget boyutu:** Bir widget'a sağ tık → Size → "Small (icon only)" → sadece ikon kalır; Medium → eski haline döner. Yeniden başlatınca da kalır.
- [ ] **Up Next / kilit tuşu animasyonu:** Girişte 140 ms, çıkışta 110 ms; gecikmeli gelmemeli.
- [ ] **Liquid Glass ayarları:** Appearance → Refraction / Dispersion / Frost kaydırıcıları anında etki eder; Frost %0 iken cam berrak, kırılma görünür.

---

## 3. Sistem, kurtarma ve başlatma

- [ ] **Restore & Quit:** Sağ tık → "Restore Native Taskbar & Quit" (veya Ayarlar → About → Restore & Quit) → Windows görev çubuğu anında geri gelir.
- [ ] **`--restore`:** Komut satırından çalıştır → görev çubuğu geri gelir.
- [ ] **Explorer yeniden başlatma:** Görev Yöneticisi → Windows Gezgini → Yeniden başlat → dock yerinde kalır, tray ikonu yenilenir, Windows görev çubuğu tekrar gizlenir.
- [ ] **Oturum kapatma / yeniden başlatma:** Bilgisayarı yeniden başlat → BetterTaskbar kapanışı engellemez; açılışta (Start with Windows veya zamanlanmış görev açıksa) masaüstü gelince kendiliğinden açılır.
- [ ] **Monitör değişikliği:** Monitör tak/çıkar veya çözünürlük değiştir → dock ve üst bar doğru yere oturur.
- [ ] **DPI:** Ölçeği %125 ve %150 yap → dock, flyout'lar, ayarlar doğru boyutta; tıklamalar doğru yere gider; köşelerde çerçeve yok.
- [ ] **Repair:** Ayarlar → General → "Repair / Re-Sync Native Taskbar Now" çalışır.

---

## 4. Dock görünümü

- [ ] **Uyarlanır yüzey (`dynamic_surface_enabled`):** Boş masaüstünde dock daha şeffaf; normal pencerede dengeli; büyütülmüş pencerede daha opak.
- [ ] **Yüzey malzemeleri:** Menü, widget ve ayarlar yüzeyleri için Glass / Solid / None, opaklık kaydırıcısı, `Theme Application Icons` ve `fallback_plate`.
- [ ] **Büyütme hızı:** Slow ve Fast hızları pürüzsüz; imleç çekilince animasyon durur (boşta GPU %0).
- [ ] **Taşma kaydırma:** Sığmayan öğelerde `<` `>` okları, `Shift+Tekerlek`, `Ctrl+Tekerlek` ve orta tuşla kaydırma.
- [ ] **pure-white kontrastı:** pure-white temasını seç → widget kartları beyaz zeminde net seçilir. Temayı daha önce elle
  düzenlemediysen güncelleme kendiliğinden gelir; düzenlediysen senin rengin kalır.
- [ ] **FullWidth kenarları:** Layout → FullWidth → çerçeve sadece masaüstüne bakan kenarda görünür; ekran kenarlarında
  yuvarlak köşe veya çizgi yok.
- [ ] **Large yazı:** Size → Large → widget yazıları da ikonlarla birlikte büyür (Medium'da biraz, Large'da belirgin).
- [ ] **Dar dock taşması:** Width → Pixels → 640 → sığmayan widget yarım kesik görünmez, son tam öğede biter; `>` oku
  kartın üstüne binmez. Tekerlek (Shift'siz) de kaydırır.

### Sağ / sol dock
Edge → Left, sonra Right ile tekrarla.
- [ ] **Floating:** Dock dikey ortalanır; uygulamalar ile widget'lar arasında ince yatay ayraç var; gölge üst/alt uçta
  kesilmez.
- [ ] **Ayraç sürükleme:** Ayracın üstüne gel → imleç ↔ olur; yatay sürükle → dock büyür/küçülür (ekran ortasına doğru
  büyür).
- [ ] **Split:** Layout → Split → uygulamalar ve widget'lar iki ayrı cam parçada, aralarında boşluk.
- [ ] **FullWidth:** Ekranın tüm yüksekliğini kaplar; pencereler dock'un altına girmez (çalışma alanı daralır).
- [ ] **Üst bar ile:** Top Bar açıkken sol/sağ dock üst barın altından başlar, üstüne binmez.
- [ ] **Taşma:** Çok widget ekle → altta `˅` oku çıkar; tekerlekle yukarı/aşağı kayar; yarım kesik öğe yok.
- [ ] **Flyout ve menüler:** Widget'a tıkla / sağ tıkla → flyout ve menü dock'un yanında (solda sağa, sağda sola) açılır,
  ekrandan taşmaz. Önizleme küçük resimleri de yanda çıkar.
- [ ] **Büyütme:** Magnification açıkken ikonlar dikey eksende büyür, komşular yukarı/aşağı itilir.
- [ ] **Otomatik gizleme:** Auto-hide → dock kenara kayar; fareyi ekranın sol/sağ kenarına götürünce geri gelir.
- [ ] **Sürükle-bırak:** Pinned bir uygulamayı dikeyde sürükle → sıra değişir.

---

## 5. Pencere yönetimi, fare ve sürükle-bırak

- [ ] **Pencere gruplama (`group_app_windows`):** Açıkken aynı uygulamanın pencereleri tek ikonda; kapalıyken her pencere ayrı ikon.
- [ ] **Sol tık:** Uygulamayı öne getirir / küçültür; kapalıysa başlatır; zıplama animasyonu çalışır.
- [ ] **Orta tık ve Shift+Sol tık:** Çalışan uygulamanın yeni penceresini açar.
- [ ] **Tekerlekle pencere değiştirme:** Birden fazla penceresi olan ikonda tekerlek → pencereler arasında geçer.
- [ ] **Boş alana çift tık:** Seçili eylem (ShowDesktop / LockPc / ToggleLauncher / Sleep) çalışır.
- [ ] **Önizleme:** Önizleme kartından pencere seçme ve kapatma çalışır.
- [ ] **Dosya sürükle-bırak:**
  - [ ] `.exe` / `.lnk` bırakınca dock'a sabitlenir.
  - [ ] Klasör bırakınca Folder Stack oluşur.
  - [ ] Dosyayı bir uygulama ikonuna bırakınca o uygulama dosyayla açılır.
  - [ ] Geri Dönüşüm Kutusu'na bırakınca siler; Show Desktop'a bırakınca Masaüstüne kopyalar.
- [ ] **Sağ tık menüsü öğeleri:** Launch New Instance, Pin/Unpin, Open File Location, Jump List öğeleri, Close Window(s), End Task (Force).
- [ ] **Okunmamış rozetleri:** Başlığında `(3) Discord` gibi sayı olan uygulamada kırmızı rozet çıkar.

---

## 6. Başlatıcı ve kısayollar

- [ ] **Uygulama arama:** Yaz → Enter veya tıklama ile uygulama açılır.
- [ ] **Akıllı komutlar (EN ve TR):**
  - [ ] `volume 60` / `ses 35%` → ana ses ayarlanır.
  - [ ] `mute` / `sessiz` → ses kapanır/açılır.
  - [ ] `brightness 70` / `parlaklık 50` → monitör parlaklığı değişir.
  - [ ] `dock top` / `dock bottom` / `dock left` / `dock right` / `dock larger` → dock konumu ve boyutu değişir.
  - [ ] `dark mode` / `light mode` / `karanlık` → tema değişir.
  - [ ] `timer 5m` / `sayaç 10` → geri sayım başlar.
  - [ ] `pomodoro` / `focus` / `odak` → Pomodoro başlar.
  - [ ] `todo Süt al` / `not Toplantı 15:00` → görev / not eklenir.
  - [ ] `web: rust direct2d` veya `? ...` → tarayıcıda arama açılır.
  - [ ] `run: notepad` veya `> ...` → komut çalışır.
  - [ ] `settings`, `taskmgr`, `lock`, `trash`, `osk` çalışır.
- [ ] **Alt+T:** Başlatıcı `todo ` ön ekiyle açılır.
- [ ] **Win tuşu:** Otomatik gizlemede Win tuşu dock'u gösterir.

---

## 7. Dynamic Island ve otomasyonlar

- [ ] **Dynamic Island:** Ekranın üst ortasında görünür; tam ekranda gizlenir; DesktopOnly / Always modları çalışır.
- [ ] **Adaya widget atama:** Clock, SystemStats, Media gibi widget'lar adaya atanınca orada görünür, `<` `>` ile sayfalanır.
- [ ] **Toplantıda medyayı duraklat:** Takvim etkinliği başlayınca çalan medya durur.
- [ ] **Pomodoro → Odak modu:** Çalışma seansında Odak Modu açılır, bitince eski haline döner.
- [ ] **Enerji tasarrufu:** Enerji Tasarrufu açıkken widget yoklaması seyrekleşir.

---

## 8. Flyout'lar

- [ ] **Medya flyout'u (müzik çalarken):** Sürüklenebilir ilerleme çubuğu, karıştır/tekrarla, oturum değiştirici, "Pause other sessions".
- [ ] **Up Next:** Şarkı değişince köşede sıradaki şarkı bildirimi çıkar.
- [ ] **Kilit tuşları:** Num Lock, Scroll Lock ve Insert bildirimi (Caps Lock denendi).
- [ ] **Uygulama filtresi:** Medya oturumlarında whitelist / blacklist doğru süzer.

---

## 9. Widget'lar

Tek tek widget kontrolü **[`widgets.md`](widgets.md)** dosyasında. Burada yalnızca özel kurulum gerekenler:

- [ ] **Takvim:** Ayarlara bir `.ics` adresi gir → Calendar widget'ı sıradaki etkinliği gösterir.
- [ ] **Bluetooth pil:** Bluetooth kulaklık/mouse bağlıyken BluetoothBattery widget'ı pil yüzdesini gösterir.
- [ ] **Pilsiz cihaz:** Masaüstü bilgisayarda Battery widget'ı "100% Battery" göstermez.

---

## 10. Profiller, dil ve kaynak tüketimi

- [ ] **Profiller ve yedek:** Ayarlar → Profiles → profil kaydet, değiştir, geri yükle. "Export Full Backup" masaüstüne zip oluşturur.
- [ ] **Dil:** Türkçeye geç → kenar menüsü ve tüm ayar satırları Türkçe. Diğer dillere geçiş de anında yansır.
- [ ] **Kaynak tüketimi:** Boşta CPU ≈ %0, GPU %0; private bellek ~40–50 MB. Üst bar açıkken de boşta CPU artmıyor.

---

## Bilinen sorunlar (henüz düzeltilmedi)

- Şu an bilinen açık sorun yok. Bulduğun sorunu buraya ekle.
