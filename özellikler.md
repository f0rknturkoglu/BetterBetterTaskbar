# BetterTaskbar Özellik Test Listesi (`özellikler.md`)

Bu kontrol listesi, **BetterTaskbar** içindeki her özelliği adım adım elle test edip hata, performans veya görsel cilalama (polish) notları tutabilmen için hazırlanmıştır.

Hızlı test komutları:
```powershell
.\target\release\bettertaskbar.exe                 # Normal başlatma
.\target\release\bettertaskbar.exe --settings      # Doğrudan Ayarlar penceresi ile aç
.\target\release\bettertaskbar.exe --restart       # Çalışan örneği temiz kapatıp yeniden başlat
.\target\release\bettertaskbar.exe --restore       # Acil durum: Windows görev çubuğunu hemen geri getir
.\target\release\bettertaskbar.exe --health        # Self-healing, heartbeat & zamanlanmış görev kontrolü
.\target\release\bettertaskbar.exe --install-autostart   # HKCU Run + Task Scheduler Logon görevi kur
.\target\release\bettertaskbar.exe --uninstall-autostart # Otomatik başlatmayı kaldır
.\target\release\bettertaskbar.exe --smoke-test    # Hızlı sistem & Direct2D sağlık testi
.\target\release\bettertaskbar.exe --perf-bench    # RAM / CPU / 200 kare Direct2D hız testi
```

---

## 1. Kurulum, Yeniden Başlatma, Self-Healing & Kurtarma

- [x] **Temiz Açılış & Taskbar Gizleme:** BetterTaskbar açıldığında önce kendi Dock pencerelerini oluşturuyor, ardından native Windows görev çubuğunu (`Shell_TrayWnd` + ikinci monitör varsa `Shell_SecondaryTrayWnd`) gizliyor.
- [ ] **Temiz Kapanış:** Sağ tık -> `Restore Native Taskbar & Quit` (veya Ayarlar -> About -> `Restore & Quit`) basıldığında Windows görev çubuğu anında eksiksiz geri geliyor.
- [x] **Watchdog ile Zorla Kapatma Kurtarması (`taskkill /F`):** BetterTaskbar çalışırken Görev Yöneticisi veya `taskkill /F /IM bettertaskbar.exe` ile zorla sonlandırıldığında;
  - [x] Arka plandaki `--watchdog` süreci native Windows görev çubuğunu otomatik geri getiriyor.
  - [x] `Self-Healing Auto-Restart` açıksa 1.2 saniye sonra BetterTaskbar kendini otomatik yeniden başlatıyor.
- [x] **Çökme Döngüsü Koruması (Circuit Breaker):** 60 saniye içinde 3'ten fazla çökme olursa sonsuz yeniden başlatma döngüsünü kesip native Windows görev çubuğunu açık bırakıyor.
- [ ] **Explorer Yeniden Başlatma / Taskbar Görünürlük Zorlama:** Görev Yöneticisi'nden `Windows Gezgini` (`explorer.exe`) yeniden başlatıldığında `TaskbarCreated` mesajı yakalanıyor, tray ikonu yenileniyor ve `replace_native_taskbar` açıksa native görev çubuğu tekrar gizleniyor.
- [ ] **Yeniden Başlatma / Oturum Kapatma (`WM_QUERYENDSESSION` / `WM_ENDSESSION`):** Bilgisayar yeniden başlatılırken Windows kapanışını engellemiyor, temiz çıkış işaretliyor ve açılışta:
  - [ ] `Start with Windows` (`HKCU\Run`) veya `Windows Task Scheduler Logon Task` (`BetterTaskbar_AutoStart`) açıksa masaüstü geldikten sonra otomatik tetikleniyor.
- [ ] **Ekran / Çözünürlük Değişikliği (`WM_DISPLAYCHANGE`):** Monitör bağlama/çıkarma veya çözünürlük değişiminde dock doğru konuma yeniden yerleşiyor.
- [ ] **Ayarlar -> `Repair / Re-Sync Native Taskbar Now`:** Tek tıkla Explorer görev çubuğunu ve dock konumunu yeniden senkronize ediyor.
- [ ] **Acil Kaçış (`--restore`) ve Sağlık Kontrolü (`--health`):** Komut satırından çalıştırıldığında beklenen çıktıyı veriyor.

> **Bulunan Sorunlar / Polish Notları (Bölüm 1):**
> - ✅ Açılışta dock oluşuyor, native görev çubuğu gizleniyor (onlarca yeniden başlatmada doğrulandı).
> - ✅ Yeni `--quit` bayrağı ile temiz kapanış: log her seferinde `exited cleanly` yazıyor. Sağ tık menüsündeki `Restore & Quit` öğesi ayrıca denenmedi.
> - ✅ `--health` → `HEALTH OK` (12 tema, 50 widget). `--smoke-test` ve `--perf-bench` de çalışıyor. `--restore` denenmedi.
> - ⚠️ Dock'u zorla kapatmak (`taskkill /F`) her seferinde kurtarma kaydı bırakıyor; bir sonraki açılışta "pending taskbar recovery journal" ile toparlanıyor (beklenen davranış).
> - ✅ (26 Kasım, otomatik) `taskkill /F` → görev çubuğu 0.7 sn içinde geri geliyor; uygulama ~1.2 sn sonra kendini yeniden başlatıp görev çubuğunu tekrar gizliyor.
> - ✅ (26 Kasım, otomatik) 60 sn içinde 4. çökmede yeniden başlatma duruyor, görev çubuğu açık kalıyor.
> - ✅ DÜZELTİLDİ: Watchdog modu log sistemini başlatmadığı için kurtarma/yeniden başlatma/circuit-breaker olayları log'a hiç yazılmıyordu.
> - ✅ `--version`, `--health`, `--smoke-test`, `--perf-bench` (27.9 MB, 0.73 ms/kare) çalışıyor. Yeni: `--quit` temiz kapanış.
> - ⏳ Kalan (elle): explorer yeniden başlatma, oturum kapatma/yeniden başlatma, ekran değişikliği, Repair butonu, `--restore`.

---

## 2. Dock Görünüm, Liquid Glass & Adaptif Yüzeyler

- [x] **Ekran Kenarları (`DockEdge`):** `Bottom`, `Top` (LumaBar tarzı üst kenar + aşağı doğru fisheye açılımı), `Left`, `Right`.
- [x] **Dock Düzen Modları (`DockLayout`):**
  - [x] `Floating` (tek yüzen cam kapsül)
  - [x] `Split` (RoundedTB tarzı: Sol uygulama kapsülü + Sağ widget/sistem kapsülü ayrı)
  - [x] `FullWidth` (tam genişlik taskbar modu)
- [ ] **Dinamik Adaptif Yüzey Opaklığı (`dynamic_surface_enabled`):**
  - [ ] Masaüstü boşken (`Desktop`) dock daha şeffaf cam oluyor.
  - [ ] Normal pencerede dengeli görünüyor.
  - [ ] Bir pencere ekranı kapladığında (`MaximizedWindow`) okunabilirlik için dock daha opak hale geliyor.
- [ ] **Sıvı İmleç Parlaması (`hover_spotlight_enabled`):** İmleç dock camı üzerinde gezerken altında yumuşak radyal parlama takip ediyor.
- [x] **12 Hazır Tema Paketi:** `aurora`, `catppuccin`, `gruvbox`, `ios-glass`, `liquid-glass`, `midnight`, `nord`, `prism`, `pure-black`, `pure-white`, `solarized`, `tokyo-night` temalarının hepsi sorunsuz uygulanıyor.
- [ ] **Cam / Yüzey Materyalleri:** Dock, Menü, Widget ve Ayarlar yüzeyleri için `Glass` / `Solid` / `None`, opaklık kaydırıcısı ve `Theme Application Icons` + `fallback_plate` seçenekleri.
- [ ] **Fisheye Büyütme & Hız (`MagnificationSpeed`):** `Slow`, `Normal`, `Fast` yay hızları pürüzsüz (60+ FPS, bozulma/taşma yok) çalışıyor; imleç çekilince animasyon zamanlayıcısı duruyor (`0%` boşta GPU).
- [x] **Açık Uygulama Göstergesi (`OpenIndicatorStyle`):** `Dot`, `LargeDot`, `Line` — alt/üst kenar yerleşimi doğru görünüyor.
- [x] **Saat Stilleri (`ClockStyle`):** `Standard`, `Flip` (bölünmüş koyu flip karoları) ve `AnalogMinimal` (canlı vektör akrep/yelkovan/saniye).
- [x] **Ekran Kaydı Görünürlüğü (`keep_in_recordings`):** Kapalıyken ekran görüntüsü / OBS kaydında dock gizleniyor; açıkken yakalanabiliyor.
- [ ] **Kenardan Boyutlandırma & Taşma Kaydırma:** Dock dış kenarlarını sürükleyerek genişlik değiştirme; taşan öğelerde `<` `>` okları, `Shift+Tekerlek`, `Ctrl+Tekerlek` ve orta tuş ile kaydırma.

> **Bulunan Sorunlar / Polish Notları (Bölüm 2):**
> - ✅ DÜZELTİLDİ: Dock penceresinin etrafında DWM'in çizdiği hayalet çerçeve.
> - ✅ DÜZELTİLDİ: Sol/sağ kenarda widget'lar dar dock'tan taşıyordu → dikey dock için ayrı kompakt widget düzeni; çalışan uygulama göstergesi ekran kenarı tarafında.
> - ✅ DÜZELTİLDİ: AnalogMinimal saatte tarih kesiliyordu.
> - ✅ DÜZELTİLDİ: Hover büyütmesi takılıyordu. Ölçüm (`BETTERTASKBAR_FRAME_STATS=1`): önce tur başına 4-6 kare >25ms, en uzun 36ms → şimdi 0 takılma, en uzun ~20ms, p95 17.2ms (60Hz). Animasyon DWM vsync pompasıyla sürülüyor, çizim UI thread'ini bloklamıyor; animasyon bitince pompa duruyor.
> - ✅ DÜZELTİLDİ: Canlı değerler (ağ hızı, CPU %, GPU sütunlarının kaybolması) dock içeriğini her saniye kaydırıyordu → widget'lar anında genişleyip ancak 10 sn sonra daralıyor; GPU okuması aralıklı başarısız olunca son değer tutuluyor. Açılıştan ~10 sn sonra tek seferlik bir oturma kalıyor.
> - 🎨 pure-white temasında widget kartları beyaz zeminde neredeyse görünmüyor.
> - 🎨 FullWidth modunda köşeler hâlâ yuvarlak (ekran kenarlarında garip duruyor).
> - 🎨 Large boyutta widget yazıları büyümüyor; sadece ikonlar büyüyor.
> - ✅ (26 Kasım) DPI ölçekleme eklendi: dock, tüm flyout'lar, başlatıcı, ayarlar, önizleme ve ada artık monitörün ölçeğine göre çiziliyor (%100'de regresyon yok; %125/%150 elle denenmeli).
> - ✅ (26 Kasım) Glass / Solid / None dock yüzeyleri doğru çiziliyor; `keep_in_recordings` kapalıyken dock ekran yakalamada görünmüyor.
> - ✅ YENİ: Ayraçtan sürükleyerek dock boyutu (macOS gibi), ayraç üzerinde ↕ imleç; kenarda ↔ imleç.
> - ✅ DÜZELTİLDİ: Kenara yapılan sıradan bir tıklama 1 px fare oynamasıyla bile genişliği değiştirip dock'u kalıcı "Pixels" moduna alıyordu; artık 4 px gerçek sürükleme gerekiyor.
> - ✅ PERFORMANS: Müzik çalarken spektrum kareleri tüm dock'u değil sadece medya kartını yeniden çiziyor → CPU bir çekirdeğin %13'ünden %6.9'una.
> - ⚠️ Dock "Pixels" genişlikte ve içerik sığmıyorsa sağdaki widget kesiliyor; taşma okları kartın üstüne biniyor.
> - ⏳ Kalan: dinamik opaklık, hover spotlight, Slow/Fast büyütme hızları.

---

## 3. Pencere Yönetimi, Fare, Klavye & Sürükle-Bırak

- [ ] **Pencere Gruplama (`group_app_windows`):** Açıkken aynı uygulamanın pencereleri tek simgede toplanıyor; kapalıyken ("never combined") her pencere ayrı simge olarak listeleniyor.
- [ ] **Sol Tık:** Uygulamayı öne getirir / küçültür; kapalıysa başlatır; basıldığında sıçrama yay animasyonu çalışır.
- [ ] **Orta Tık & `Shift + Sol Tık`:** Çalışan uygulamanın yeni bir penceresini/örneğini başlatır (`middle_click_new_instance`).
- [ ] **Fare Tekerleği ile Pencere Değiştirme (`wheel_switch_app_windows`):** Birden fazla penceresi açık bir uygulama simgesi üzerinde tekerlek çevirince o uygulamanın pencereleri arasında geçiş yapar.
- [ ] **Boş Alana Çift Tıklama (`EmptySpaceDoubleClickAction`):** Dock'taki boş bir bölgeye çift tıklandığında seçili eylem (`ShowDesktop` / `LockPc` / `ToggleLauncher` / `Sleep`) tetiklenir.
- [ ] **Sabitli Simge Sürükle-Sırala:** Sabitlenmiş uygulama simgelerini fareyle yatay sürükleyip başka bir sabitli simgenin üzerine bırakınca sıralama güncellenir ve kaydedilir.
- [ ] **Dosya Sürükle-Bırak (Drag & Drop):**
  - [ ] `.exe` / `.lnk` bırakınca dock'a sabitlenir.
  - [ ] Klasör bırakınca **Folder Stack** oluşur.
  - [ ] Herhangi bir dosyayı çalışan/sabitli bir uygulama simgesinin üzerine bırakınca o uygulama ilgili dosya argümanıyla açılır.
  - [ ] Geri Dönüşüm Kutusu'na dosya bırakınca çöp kutusuna siler; Show Desktop üzerine bırakınca Masaüstüne kopyalar.
- [ ] **Sağ Tık Bağlam Menüsü:** `Launch New Instance`, `Pin/Unpin`, `Open File Location`, yerel `.lnk` **Jump List** öğeleri, `Close Window(s)`, `End Task (Force)`.
- [x] **DWM Canlı Pencere Önizlemeleri:** Açık uygulamanın üzerine gelince canlı DWM önizleme kartı açılıyor; önizleme üstünden pencere seçme ve kapatma (`Close`) çalışıyor.
- [ ] **Okunmamış Bildirim Rozetleri:** Başlığında `(3) Discord` veya `[5] Slack` gibi sayı olan uygulamalarda kırmızı okunmamış rozet görünüyor.

> **Bulunan Sorunlar / Polish Notları (Bölüm 3):**
> - ✅ Uygulama üzerine gelince canlı DWM önizleme kartı açılıyor (çerçevesiz, koyu/açık temada doğru). Önizlemeden pencere seçme/kapatma denenmedi.
> - ✅ YENİ (26 Kasım): Sabitli uygulamalar ve widget'lar sürüklenerek sıralanabiliyor; öğe imleci takip ediyor, diğerleri kayarak yer açıyor, bırakınca kaydediliyor.
> - ✅ DÜZELTİLDİ: Sağ tık menüsü imleçte açılıp dock'un altında kalıyordu; artık dock'un dış kenarına bağlı açılıyor.
> - ✅ YENİ: Klasör yığınına tıklayınca macOS tarzı yelpaze (en yeni 9 öğe + "Open in Explorer"); sağ tıkta "klasörü aç" duruyor.
> - ✅ DÜZELTİLDİ (26 Kasım, kullanıcı bildirdi): Sürükleyip bırakınca uygulama açılıyordu. `ReleaseCapture` anında gelen `WM_CAPTURECHANGED` sürükleme durumunu siliyordu; aynı hata ayraçla boyutun kaydedilmesini ve kenardan boyutlandırmayı da bozuyordu.
> - ✅ DÜZELTİLDİ (kullanıcı bildirdi): Önizleme penceresi geç kapanıyordu (önizlemenin üstünden çıkınca hiç kapanmıyordu). Artık Windows gibi: imleç ikonun, önizlemenin ve aradaki boşluğun dışına çıkınca 250 ms sonra kapanıyor; sürükleme başlayınca anında kapanıyor.
> - ✅ İkonlar 256 px jumbo kaynaktan alınıp 128 px'e indiriliyor (yalnızca küçük ikonu olan uygulamalarda 48 px'e dönülüyor) → büyütmede ve yüksek DPI'da keskin.
> - ⏳ Kalan (elle): gruplama, sol/orta tık, tekerlek ile pencere değiştirme, çift tık, dosya sürükle-bırak, okunmamış rozetler.

---

## 4. Akıllı Komut Başlatıcı (`Alt+Space`) & Kısayollar

- [x] **Başlatıcı Aç/Kapa:** `Alt+Space` (veya ayarlı kısayol) ile açılıyor; `Esc` veya odak kaybında kapanıyor.
- [ ] **Uygulama Arama:** Başlat Menüsü `.lnk` uygulamalarını hızlıca filtreleyip `Enter` veya tıklamayla açıyor.
- [ ] **Doğal Dil Akıllı Komutları (EN & TR):**
  - [ ] `volume 60` / `ses 35%` -> Ana sesi ayarlıyor.
  - [ ] `mute` / `sessiz` -> Sesi kapatıp açıyor.
  - [ ] `brightness 70` / `parlaklık 50` -> Monitör DDC/CI parlaklığını ayarlıyor.
  - [ ] `dock top` / `dock bottom` / `dock left` / `dock right` / `dock larger` -> Dock konum ve ölçeğini değiştiriyor.
  - [ ] `dark mode` / `light mode` / `karanlık` -> Tema değiştiriyor.
  - [ ] `timer 5m` / `sayaç 10` -> Geri sayım başlatıyor.
  - [ ] `pomodoro` / `focus` / `odak` -> Pomodoro zamanlayıcısını başlatıyor.
  - [ ] `todo Süt al` / `not Toplantı 15:00` -> Kalıcı Görev / Not ekliyor.
  - [x] `= (12 + 8) * 3 / 2` -> Anında matematik sonucu banner'ında hesaplıyor (`= 30`).
  - [ ] `web: rust direct2d` veya `? ...` -> Varsayılan tarayıcıda arama açıyor.
  - [ ] `run: notepad` veya `> ...` -> Komut / uygulama çalıştırıyor.
  - [ ] `settings`, `taskmgr`, `lock`, `trash`, `osk` komutları çalışıyor.
- [ ] **`Win+1..0` Dock Slot Kısayolları (`win_number_shortcuts`):** İlk 10 dock uygulamasını doğrudan öne getiriyor veya başlatıyor.
- [ ] **`Alt+T` Hızlı Yapılacak (`todo_hotkey_enabled`):** Başlatıcıyı doğrudan `"todo "` ön ekiyle açıyor.
- [ ] **`Win` Tuşu ile Dock Gösterme (`reveal_dock_on_win_key`):** Otomatik gizli dock'u ortaya çıkarıyor.

> **Bulunan Sorunlar / Polish Notları (Bölüm 4):**
> - ✅ DÜZELTİLDİ (ciddi): Alt+Space ile açılan başlatıcı klavye odağını almıyordu; yazılan metin arkadaki uygulamaya gidiyordu. Artık açılınca öne geçiyor (doğrulandı).
> - ✅ DÜZELTİLDİ: Arama sadece ASCII küçük harfle eşleşiyordu ve sıralama yoktu → önek > kelime başı > içerik sıralaması, Türkçe karakter desteği.
> - ✅ Yeniden tasarlandı: arama ikonu, imleç, uygulama ikonları, seçili satır vurgusu, alt bilgi satırı. `= (12+8)*3/2` → `= 30` doğrulandı; Esc ile kapanıyor.
> - ⏳ Kalan: Enter ile uygulama açma, diğer akıllı komutlar (volume, brightness, dock, timer, todo, web, run), Win+1..0, Alt+T, Win ile dock gösterme.

---

## 5. Dynamic Island & Çapraz Widget Otomasyonları

- [ ] **Dynamic Island:** Ekran üst ortasında etkileşimli kapsül görünüyor; tam ekranda gizleme (`dynamic_island_hide_in_fullscreen`) ve masaüstü modu (`DesktopOnly` / `Always`) çalışıyor.
- [ ] **Widget Atama & Sayfalama:** `Clock`, `SystemStats`, `Media` vb. widget'lar Dynamic Island'a atanınca dock yerine adada görünüyor ve `<` `>` ile sayfalanabiliyor.
- [ ] **Toplantıda Medya Duraklat (`pause_media_on_meeting`):** Takvim etkinliği başladığında çalan medyayı otomatik duraklatıyor.
- [ ] **Pomodoro Odak Modu (`focus_mode_on_pomodoro`):** Pomodoro çalışma seansında Odak Modunu otomatik açıyor, bitince eski haline döndürüyor.
- [ ] **Pil Tasarrufu Senkronu (`save_battery_on_energy_saver`):** Enerji Tasarrufu etkinken arka plan widget yoklama sıklığını `3x` azaltıyor.

> **Bulunan Sorunlar / Polish Notları (Bölüm 5):**
> - ✅ Ada penceresinin DWM arka planı/köşesi ada şekliyle çakışıyordu → ada artık kendi şeklini çiziyor (kod düzeltmesi; ekranda henüz test edilmedi).
> - ⏳ Kalan: bölümün tamamı test edilmedi.

---

## 6. Fluent 2 OSD Flyout Paketi (Tüm Özellikler Ücretsiz Açık)

- [ ] **Media Flyout:** Şarkı değişiminde / medya tuşlarında görünüyor; albüm kapağı, domine eden renk vurgusu, Oynat/Duraklat/Önceki/Sonraki, Karıştır/Yinele, sürüklenebilir Seekbar, oturum değiştirici ve `Pause other sessions` çalışıyor.
- [ ] **Up Next Flyout:** Parça geçişinde sağ üst/seçili köşede yeni şarkı bildirimi görünüyor.
- [ ] **Volume & Per-App Mixer OSD:** Ses tuşlarında veya Ses widget'ına tıklayınca açılıyor; ana ses kaydırıcısı, sessiz butonu ve alt okla açılan **uygulama bazlı WASAPI mikseri** (aktif uygulamalarda tepe vurgusu ile) sorunsuz çalışıyor; native Windows ses OSD'si temiz gizlenip kapanışta geri veriliyor.
- [ ] **Lock Keys OSD:** Caps Lock / Num Lock / Scroll Lock / Insert basıldığında animasyonlu OSD görünüyor.
- [ ] **Taskbar Media Widget & Audio Visualizer:** Dock üzerindeki medya kartında albüm resmi, satır içi kontroller, kayan uzun şarkı adı (marquee), üzerinde tekerlekle ses ayarlama ve gerçek zamanlı **WASAPI 2048-nokta FFT ses spektrum çubukları** (sessizken otomatik uyuyor).
- [ ] **App Filtering:** Whitelist / Blacklist filtresi istenen medya uygulamalarını doğru süzüyor.

> **Bulunan Sorunlar / Polish Notları (Bölüm 6):**
> - ✅ DÜZELTİLDİ: Tüm flyout'larda (medya, ses, kilit tuşları, sıradaki şarkı, tray, önizleme, başlatıcı, ayarlar) dışta ikinci bir çerçeve vardı (DWM 8px köşe ile bizim 14-16px köşe uyuşmuyordu; yüksek DPI'da fark büyüyordu). Yüzey artık DPI'a göre DWM köşesiyle birebir hizalı.
> - ✅ DÜZELTİLDİ: Medya ve ses flyout'ları ekranın sol köşesinde açılıyordu → kendi dock widget'larının tam üstünde açılıyorlar; biri açılınca diğeri kapanıyor.
> - ✅ Medya flyout'u yeniden tasarlandı (yuvarlak kapak, oynatıcı çipi, sabitleme, ikonlu karıştır/tekrarla, hover efektleri). Açık/koyu temada medya yokken doğrulandı.
> - ✅ Ses flyout'u yeniden tasarlandı (uygulama ikonları, ikona tıklayınca sessiz, kendi oturumumuz gizli, sürüklerken fare yakalama). Mikser açık/koyu temada doğrulandı.
> - ✅ DÜZELTİLDİ: Kilit tuşu bildirimi her tuş/durum için farklı boyuttaydı → sabit 248×58. Caps Lock bildirimi ekranda doğrulandı; Num/Scroll Lock ve Insert denenmedi.
> - ✅ DÜZELTİLDİ: Görselleştirici, medya yokken ve neredeyse sessiz akışlarda UI'ı saniyede 30 kez uyandırıyordu → sadece Medya widget'ı varken ve çalan bir şey olduğunda ses yakalıyor.
> - ⏳ Kalan: çalan müzikle medya flyout işlevleri (seek, karıştır/tekrarla, oturum değiştirici, pause others), Up Next, ses tuşlarında OSD, uygulama filtreleme.

---

## 7. 50 Modüler Widget Kontrol Listesi

### A. Time & Weather
- [ ] `Clock` (Standart / Flip / Analog stiller, 12h/24h, tıklayınca saniye aç/kapa)
- [x] `WorldClocks` (Çoklu şehir UTC saat farkları)
- [x] `SunriseSunset` (Gün doğumu & gün batımı saatleri)
- [x] `Weather` (Sıcaklık, hava durumu & °C/°F birimi)
- [x] `DayProgress` (Günün ilerleme yüzdesi halkası)
- [ ] `Stopwatch` (Tıkla başlat / duraklat)
- [ ] `Countdown` (Geri sayım halkası & tıkla başlat/duraklat)

### B. System & Hardware
- [ ] `SystemStats` (CPU, RAM, GPU %, GPU sıcaklık — tıkla Task Manager aç)
- [x] `TopCpu` (En çok CPU kullanan süreç & yüzdesi)
- [x] `TopRam` (En çok RAM kullanan süreç & MB değeri)
- [ ] `Brightness` (DDC/CI parlaklık — üzerinde fare tekerleği ile %5 artır/azalt, tıklayınca kademeli değiştir)
- [x] `NetSpeed` (Canlı İndirme ↓ / Yükleme ↑ hızı)
- [ ] `Battery` (Pil yüzdesi, şarj/enerji tasarrufu durumu)
- [ ] `BluetoothBattery` (Bluetooth cihaz & XInput gamepad pil seviyeleri)
- [x] `Storage` (Disk doluluk oranı & boş alan)
- [ ] `UsbEject` (Takılı USB sürücüyü listeler; tıkla güvenli çıkar)
- [ ] `OnScreenKeyboard` (Tıkla Ekran Klavyesini aç)
- [ ] `Notifications` (Tıkla Windows Bildirim Merkezini `Win+N` aç)
- [ ] `VirtualDesktops` (Tıkla/tekerlek çevir Sanal Masaüstleri arasında geç)
- [ ] `PowerMenu` (Tıkla `Lock PC` / `Sleep` / `Restart` / `Shutdown` / `Task Manager` menüsü aç)

### C. AI Quotas (12 Sağlayıcı + Birleşik Özet)
- [x] `AiLimits`
- [x] `AiUsageClaude`
- [x] `AiUsageChatGpt`
- [x] `AiUsageGemini`
- [x] `AiUsageGrok`
- [x] `AiUsageGlm`
- [x] `AiUsageCodex`
- [x] `AiUsageAntigravity`
- [x] `AiUsageOpenCode`
- [x] `AiUsageCopilot`
- [x] `AiUsageDeepSeek`
- [x] `AiUsageOpenRouter`
- [x] `AiUsageCursor`

### D. Media & Controls
- [ ] `Media`
- [ ] `Audio`
- [ ] `Microphone` (Tıkla mikrofonu sessize al / aç)
- [ ] `QuickSettings` (Night Light + hızlı ağ paneli)
- [ ] `DoNotDisturb` (Tıkla Rahatsız Etmeyin / Focus Mode aç-kapa)
- [x] `KeyboardLayout` (Aktif klavye dili: TR / ENG vb.)

### E. Productivity
- [ ] `Focus` (Pomodoro zamanlayıcı & çalışma/mola aşaması)
- [x] `ScreenTime` (Günlük toplam ekran süresi & en çok kullanılan uygulama)
- [ ] `Todos` (Bekleyen yapılacak sayısı; tıklayınca `todo ` ekleme açılır)
- [ ] `Notes` (Son hızlı not önizlemesi; tıklayınca `note ` ekleme açılır)
- [ ] `Calendar` (RFC-5545 `.ics` akışlarından sıradaki toplantı ve kalan süre)
- [ ] `RecentFiles` (Tıkla Windows Son Kullanılan Dosyalar klasörünü aç)
- [ ] `ActiveWindow` (Aktif pencere adı/başlığı; tıklayınca ekranı kapla/geri yükle)
- [ ] `ClipboardQuick` (Panodaki son metin önizlemesi; tıklayınca `Win+V` pano geçmişini aç)

### F. Developer & Finance
- [x] `Crypto` (Binance canlı kripto fiyat özeti)
- [x] `Currency` (Frankfurter canlı döviz kuru dönüşümü)
- [ ] `GitHubActivity` (GitHub açık event / push özeti)

> **Bulunan Sorunlar / Polish Notları (Bölüm 7):**
> - ✅ 50 widget'ın hepsi dock'ta çiziliyor, hiçbirinde metin taşması yok (5 grup halinde ekran görüntüsüyle doğrulandı). İşaretlenenler yalnızca görüntü amaçlı olanlar; tıklama davranışı olan widget'ların tıklamaları denenmedi.
> - ✅ Widget genişlikleri artık gerçek metin ölçümüyle hesaplanıyor; taşan metin "…" ile bitiyor.
> - ✅ Yeni tasarım: ikon/halka + iki satır; SystemStats ve WorldClocks etiketli sütunlar (yük çubuklu).
> - ✅ DÜZELTİLDİ: Kronometre "SW" → "Stopwatch/Running"; Mikrofon "Mic ON / Capture" → "On / Microphone"; TopCpu/TopRam işlem adı "…" ile kısalıyor.
> - 🎨 SunriseSunset ikinci satırı hâlâ "☾" sembolü içeriyor.
> - ⚠️ Battery masaüstünde de "100% Battery" gösteriyor olabilir (pili olmayan cihazda doğrulanmalı).
> - ⏳ Kalan: Calendar (.ics akışıyla), BluetoothBattery (bağlı cihazla), tüm tıklama davranışları.

---

## 8. Profiller, Yedekleme, Dil & Kaynak Tüketimi

- [ ] **Profiller:** `Profiles` sekmesinde mevcut düzeni `'Work'` profili olarak kaydetme ve tek tıkla geri uygulama.
- [ ] **.zip Yedekleme:** `Export Full Backup Archive (.zip)` Masaüstüne eksiksiz yedek oluşturuyor.
- [ ] **14 Dil Desteği:** ⚠️ (26 Kasım) Türkçede kenar menüsü çevriliyor ama ayar satırlarının başlık/açıklamaları koda sabit İngilizce yazılmış.
  Orijinal madde: Türkçe (`tr-TR`) ve diğer diller arasında geçiş anında tüm arayüze yansıyor.
- [ ] **Kaynak Tüketimi Kontrolü (Task Manager):**
  - [ ] Boşta RAM kullanımı ~25–35 MB aralığında.
  - [ ] Fare hareketi yokken boşta CPU ≈ %0, boşta GPU = %0.

> **Kaynak Ölçümleri (26 Kasım 2026, güncel):** boşta (müzik yok) ~%0.9 çekirdek; müzik çalarken %6.9 çekirdek (önce %13); private ~42–48 MB; `--perf-bench` 27.9 MB.
>
> **Kaynak Ölçümleri (25 Kasım 2026, 1920×1080, %100 ölçek):**
> - Boşta CPU: bir çekirdeğin ~%0.86'sı (önce %2.7). Task Manager'da çok çekirdekte ≈%0.1 görünür. Ana thread'in 1 Hz yenilemesi ~2.5 ms sürüyor.
> - Bellek: private ~41 MB (önce 63 MB), working set ~81 MB (önce 95 MB). Working set'in büyük kısmı paylaşımlı DLL sayfaları (GPU sürücüsü, NVML, WinRT). Tek render target'lı `--perf-bench` 29 MB. Listedeki "~25–35 MB" hedefi private bellek için yakın, working set için tutmuyor.
> - Kullanılmayan pencereler artık GPU kaynağı ayırmıyor; ayarlar ve başlatıcı kapanınca kaynaklarını bırakıyor; GPU sürücüsü sıfırlanınca pencereler yeniden oluşuyor.
> - Hover sırasında çizim ~2.7 ms/kare.
>
> **Genel Değerlendirme & Öncelikli İyileştirmeler (26 Kasım):**
> 1. **AI kota widget'ları gerçek veri okumuyor:** yalnızca yerel oturum dosyası var mı diye bakıyor, kota hep %0. Gerçek kota için sağlayıcı API'leri (OpenRouter, DeepSeek vb. anahtarla) gerekiyor.
> 2. **Ayarlar penceresinin çevirisi:** satır metinleri koda sabit İngilizce.
> 3. **Taşma durumu:** sabit genişlikte içerik sığmayınca kesilme ve ok çakışması.
> 4. Küçük cilalar: pure-white kart kontrastı, FullWidth köşeleri, Large boyutta yazı ölçeği.
>
> **26 Kasım'da ayrıca düzeltilenler:** hava durumu yalnızca açılışta bir kez çekiliyordu (artık 30 dk'da bir ve şehir değişince); ayarlar penceresi açılınca odak almıyordu; widget ayarları (hava durumu şehri, dünya saatleri, gün doğumu konumu, kripto, döviz, GitHub, takvim) artık ayarlardan girilebiliyor; kenar menüsüne simgeler; Fluent tarzı aç/kapa düğmeleri.


---

## 9. Elle Test Listesi

Elle denenecek maddeler ayrı dosyada: **`elle-test.md`**.

---

## 10. Rakip Karşılaştırması — OpenTaskbar v0.3.4 (26 Kasım, aynı makine, boşta, müzik yok, 30 sn ölçüm)

| | BetterTaskbar (widget yok) | BetterTaskbar (~10 widget) | OpenTaskbar v0.3.4 (widget yok) |
|---|---|---|---|
| Boşta CPU (bir çekirdeğin) | %1.25 | %0.99 | %0.99 |
| Private bellek | 41 MB | 44.5 MB | 58 MB |
| Working set | 88 MB | 91.5 MB | 47 MB |
| Thread / handle | 20 / 736 | 20 / 743 | 21 / 1082 |
| Dağıtım boyutu | 3.7 MB | 3.7 MB | 172.8 MB (self-contained .NET) |

- Boşta CPU ölçüm gürültüsü içinde eşit.
- Private bellekte ~%25 daha az, handle sayısında ~%30 daha az, dağıtım boyutunda ~46 kat daha küçüğüz.
- Working set'te OpenTaskbar daha düşük: bizde fazladan NVIDIA `nvml.dll` (16.5 MB, GPU sıcaklığı) ve D3D11 cihazı yükleniyor.
- Ölçülemeyenler: OpenTaskbar'ın hover akıcılığı ve müzik çalarkenki CPU'su (bizde %6.9).
