# BetterTaskbar Widget Kontrol Listesi (`widgets.md`)

Bu liste, mevcut **55 yerleşik widget** ile **çoklu özel betik widget'larını (`custom:*`)** ve ortak widget etkileşimlerini tek tek kontrol edip bulduğun sorunları not düşebilmen için hazırlanmıştır.

- Sorunsuz çalışan maddeleri `[x]` olarak işaretleyebilirsin.
- Herhangi bir widget'ta hata, görsel bozukluk veya eksik davranış görürsen doğrudan maddenin altına ya da bölüm sonundaki `Sorunlar / Notlar` alanına yazabilirsin.

---

## 1. Time & Weather (7)

- [ ] `Clock` — Saat/tarih (`Standard`, `Flip`, `AnalogMinimal` stilleri; 12h/24h, saniye). **Tıkla:** Aylık takvim + dünya saatleri + saniye aç/kapa popover'ı açılır. **Ayarlar:** Var.
- [ ] `WorldClocks` — Çoklu şehir saatleri (sütunlu görünüm, en fazla 3 şehir; çok kelimeli şehirler baş harfle `NY`/`LA`, farklı gündeki şehirler `+1`/`−1` etiketli). Small modda yerel saatten farklı ilk şehir, etiket üstte saat altta; şehir yoksa `UTC` saati. **Ayarlar:** Var.
- [ ] `SunriseSunset` — Canlı güneş/ay yay grafiği, gün doğumu (`↑`) ve gün batımı (`↓`) saatleri ve sonraki olaya kalan süre (`Sunset in 3h 56m`; gün ışığı süresi ipucunda); kutup bölgelerinde `Polar night` / `Midnight sun`; Small modda mini güneş yayı + sonraki saat. **Tıkla:** Güneş yayı, solar öğlen, alacakaranlık ve altın saatler popover'ı açılır. **Ayarlar:** Var.
- [ ] `Weather` — Koşula göre renkli gökyüzü ikonu (güneş / parçalı bulut / bulut / yağmur / kar / fırtına / sis), sıcaklık (°C/°F, `−` eksi işaretiyle), hava durumu ve (yağışlı değilse) yağmur ihtimali; Small modda ikon + sıcaklık. Tahmin popover'ında her gün kendi ikonu ve ilk gün `Today` olarak görünür. **Tıkla:** Detaylı hava tahmini popover'ı açılır. **Ayarlar:** Var.
- [ ] `DayProgress` — Gün ilerleme halkası + saat ikonu, yüzde ve kalan süre, `W / M / Y` (hafta/ay/yıl) özeti ve ilerleme çubuğu; Small modda dairesel yüzde halkası. **Tıkla:** Gün / Hafta / Ay / Yıl detaylı ilerleme popover'ı açılır.
- [ ] `Stopwatch` — 60 saniye tur halkası, geçen süre, satır içi Başlat/Duraklat ve Tur/Sıfırla düğmeleri; Small modda durum halkası + canlı süre/ikon. **Tıkla:** Canlı tur geçmişli (Lap) Kronometre popover'ı açılır. **Sağ tık:** Start/Pause, Record lap, Reset.
- [ ] `Countdown` — Kalan süre halkası, süre (çalışırken bitiş saati `Ends 13:51`) ve satır içi Başlat/Duraklat/Yeniden Başlat + Sıfırla/`+1m` düğmeleri; Small modda durum halkası + kalan süre/etiket. **Tekerlek:** ±1 dk ayarlar. **Tıkla:** Ön ayarlı (`1m`–`1h`), ±1m/±5m butonlu Geri Sayım popover'ı açılır. **Sağ tık:** Start/Pause, Reset, Presets.

> **Sorunlar / Notlar:**
> - 

---

## 2. System & Hardware (13)

- [ ] `SystemStats` — CPU, RAM, GPU %, GPU sıcaklığı ve pil sütunlu sayaçları; Small modda 2 katlı CPU/RAM mini çubukları. **Tıkla:** Özet rozetli ve canlı grafikli Sistem detay popover'ı (ve Task Manager kısayolu) açılır. **Ayarlar:** Var.
- [ ] `TopCpu` — En çok CPU kullanan uygulama (dosya adı yerine `VS Code`, `Chrome`; `16% · CPU 34% total`, boştayken `CPU idle`), yük halkası ve alt yük çubuğu; Small modda CPU yük halkası + yüzde. **Tıkla:** İlk 5 CPU tüketen işlem listesi popover'ı ve Task Manager açılır.
- [ ] `TopRam` — En çok RAM kullanan uygulama (uygulama adıyla; bilinmiyorsa `Memory · 92% in use`), bellek halkası ve alt bellek çubuğu; Small modda bellek halkası + değer (`1.8G` / `840M`). **Tıkla:** İlk 5 RAM tüketen işlem listesi popover'ı ve Task Manager açılır.
- [ ] `Brightness` — Monitör DDC/CI parlaklık yüzdesi, kehribar halka ve alt parlaklık çubuğu; Small modda parlaklık halkası + yüzde. **Tekerlek:** %5 artır/azalt. **Tıkla:** Çoklu monitör sürgülü, hazır yüzdeli (`25–100%`) ve Night Light düğmeli Parlaklık popover'ı açılır.
- [ ] `NetSpeed` — Canlı indirme (`↓`) / yükleme (`↑`) ağ hızı ve çift etkinlik çubuğu (1 KB/s altı `0 KB/s`, tamamen boştayken kart soluklaşır); Small modda kompakt `↓`/`↑` hızları. **Tıkla:** Oturum toplamı ve canlı indirme/yükleme grafikli Ağ Trafiği popover'ı açılır.
- [ ] `Battery` — Dinamik vektör pil göstergesi (doluluk + şarj şimşeği), yüzde ve kalan süre / durum; Small modda pil halkası + yüzde. **Tıkla:** Güç kaynağı, kalan süre ve pil tasarrufu detaylı Pil popover'ı açılır.
- [ ] `BluetoothBattery` — Bağlı Bluetooth cihaz ve XInput gamepad pil halkası + cihaz ikonu (pili azalan cihaz varsa en düşük olanı öne çıkar, ipucunda tüm cihazlar listelenir); Small modda cihaz ikonu + pil halkası. **Tıkla:** Kablosuz cihazlar pil halkası grid popover'ı (Yenile düğmeli) açılır. **Ayarlar:** Var.
- [ ] `Storage` — Ana diskin boş alanı (`C: 184 GB free`; %90 üstünde kırmızı `Almost full · 98% used`), kullanım halkası ve alt kapasite çubuğu; Small modda doluluk halkası + boş alan. **Tıkla:** Gezgin'de açılabilen tüm disk sürücüleri popover'ı açılır.
- [ ] `UsbEject` — Takılı çıkarılabilir USB sürücü sayısı/adı (tekrarsız `VENTOY (E:)`; Small modda sürücü harfi `E:`) ve güvenli çıkar ikonu (`Eject`); Small modda çıkar ikonu + sürücü etiketi. **Tıkla:** Sürücüleri `Open` / `Eject` seçenekleriyle listeleyen USB popover'ı açılır.
- [ ] `OnScreenKeyboard` — Ekran Klavyesi durumu (`Keyboard` · `On screen` / `Click to show`); Small modda durum vurgulu klavye ikonu. **Tıkla:** Ekran Klavyesini (`osk.exe`) açar/kapatır. **Sağ tık:** Toggle OSK, Touch Keyboard (`TabTip`), erişilebilirlik.
- [ ] `Notifications` — `Notifications` başlığı ve durum (`Win+N` / `Do not disturb on`); Small modda DND uyarılı zil ikonu. **Tıkla:** Windows Bildirim Merkezini (`Win+N`) açar. **Sağ tık:** Bildirim Merkezi, DND aç/kapa, Bildirim ayarları.
- [ ] `VirtualDesktops` — Aktif sanal masaüstü (`Desk X/Y`), masaüstü nokta şeridi ve satır içi `<` / `>` geçiş düğmeleri; Small modda masaüstü çerçevesi + nokta şeridi. **Tekerlek:** Masaüstleri arasında geçiş. **Tıkla:** Masaüstü kartları, Yeni/Kapat ve Task View popover'ı açılır.
- [ ] `PowerMenu` — Vurgulu güç ikonu ve özet etiketi; Small modda dairesel güç düğmesi. **Tıkla:** `Lock PC` / `Sleep` / `Restart` / `Shutdown` + `Task Manager` kartlı Güç Menüsü popover'ı açılır.

> **Sorunlar / Notlar:**
> - 

---

## 3. AI Quotas (13)

- [ ] `AiLimits` — En yüksek aktif AI kotasını (`Claude 68%` vb., halkanın ortasında o sağlayıcının logosu), ikinci sağlayıcı özetini (`Gemini 68% · 10 active`; hiçbiri yoksa `None set up`), 4'e kadar renkli çoklu sağlayıcı mini çubuğunu, zirve kota halkasını ve satır içi `Refresh` (`↻`) düğmesini gösterir; Small modda aktif kota yüzdesi + durum noktalı dairesel halka. **Tıkla:** Mod seçicili (`Highest` / `5h` / `7d`), `Active / All 12` filtreli, odak kartlı ve canlı `Refresh` düğmeli AI Usage & Quotas popover'ı açılır. **Sağ tık:** Refresh quotas now, Ring mode (`Highest` / `5h` / `7d`). **Ayarlar:** Var.
- [ ] `AiUsageClaude` — Claude logolu, marka renkli kullanım halkası, `5h`/`7d` ikili ilerleme çubuğu, token özeti ve satır içi `Refresh` düğmesi; Small modda `CL` + `%` halkası. **Tıkla:** Claude odak kartlı AI Usage & Quotas popover'ı. **Sağ tık:** Refresh, Ring mode. **Ayarlar:** Var. **Veri:** Claude Code CLI ile oturum açılmışsa Anthropic'in kendi kullanım uç noktasından gerçek 5h/7d yüzdesi ve sıfırlanma; yoksa yüzde uydurulmaz: limit dolduysa `Resets in …` (dökümdeki limit olayından), değilse plan (`Claude Pro`) ve son 5 saatteki token etkinliği gösterilir.
- [ ] `AiUsageChatGpt` — ChatGPT (`CG`) marka renkli kullanım halkası, `5h`/`7d` ikili çubuğu, oturum/token özeti ve satır içi `Refresh` düğmesi; Small modda `CG` + `%` halkası. **Tıkla:** ChatGPT odak kartlı popover. **Sağ tık:** Refresh, Ring mode. **Ayarlar:** Var.
- [ ] `AiUsageGemini` — Gemini CLI (`GM`) marka renkli kullanım halkası, `5h`/`7d` ikili çubuğu, token özeti ve satır içi `Refresh` düğmesi; Small modda `GM` + `%` halkası. **Tıkla:** Gemini odak kartlı popover. **Sağ tık:** Refresh, Ring mode. **Ayarlar:** Var. **Veri:** Antigravity açıksa Google AI planının gerçek Gemini kotası (tek havuz, tek çubuk, `Resets in …`); yalnızca Gemini CLI varsa etkinlik gösterilir (CLI kota bildirmez).
- [ ] `AiUsageGrok` — Grok (`GK`) marka renkli kullanım halkası, `5h`/`7d` ikili çubuğu, API/token özeti ve satır içi `Refresh` düğmesi; Small modda `GK` + `%` halkası. **Tıkla:** Grok odak kartlı popover. **Sağ tık:** Refresh, Ring mode. **Ayarlar:** Var.
- [ ] `AiUsageGlm` — GLM Coding Plan (`GL`) marka renkli kullanım halkası, `5h`/`7d` ikili çubuğu, API/token özeti ve satır içi `Refresh` düğmesi; Small modda `GL` + `%` halkası. **Tıkla:** GLM odak kartlı popover. **Sağ tık:** Refresh, Ring mode. **Ayarlar:** Var.
- [ ] `AiUsageCodex` — Codex (`CX`) marka renkli kullanım halkası, `5h`/`7d` ikili çubuğu, token özeti ve satır içi `Refresh` düğmesi; Small modda `CX` + `%` halkası. **Tıkla:** Codex odak kartlı popover. **Sağ tık:** Refresh, Ring mode. **Ayarlar:** Var.
- [ ] `AiUsageAntigravity` — Antigravity  marka renkli kullanım halkası, model grubu/`5h`/`7d` ikili çubuğu ve satır içi `Refresh` düğmesi; Small modda `AG` + `%` halkası. **Tıkla:** Antigravity odak kartlı popover. **Sağ tık:** Refresh, Ring mode. **Ayarlar:** Var. **Veri:** Çalışan Antigravity'nin yerel sunucusundan (`~/.gemini/antigravity/daemon/hub_*.json`, yalnızca 127.0.0.1) gerçek Gemini ve Claude/GPT-OSS havuzları, sıfırlanma saatleri ve plan; popover çubukları `Gemini` / `Claude` etiketli. Antigravity kapalıysa `Open Antigravity`.
- [ ] `AiUsageOpenCode` — OpenCode (`OC`) marka renkli kullanım halkası, `5h`/`7d` ikili çubuğu ve satır içi `Refresh` düğmesi; Small modda `OC` + `%` halkası. **Tıkla:** OpenCode odak kartlı popover. **Sağ tık:** Refresh, Ring mode. **Ayarlar:** Var.
- [ ] `AiUsageCopilot` — GitHub Copilot (`CP`) marka renkli kullanım halkası, `5h`/`7d` ikili çubuğu ve satır içi `Refresh` düğmesi; Small modda `CP` + `%` halkası. **Tıkla:** Copilot odak kartlı popover. **Sağ tık:** Refresh, Ring mode. **Ayarlar:** Var.
- [ ] `AiUsageDeepSeek` — DeepSeek (`DS`) canlı API bakiye/kota halkası, `5h`/`7d` çubuğu ve satır içi `Refresh` düğmesi; Small modda `DS` + `%` halkası. **Tıkla:** DeepSeek odak kartlı popover. **Sağ tık:** Refresh, Ring mode. **Ayarlar:** Var.
- [ ] `AiUsageOpenRouter` — OpenRouter (`OR`) canlı kredi/kullanım halkası, `5h`/`7d` çubuğu ve satır içi `Refresh` düğmesi; Small modda `OR` + `%` halkası. **Tıkla:** OpenRouter odak kartlı popover. **Sağ tık:** Refresh, Ring mode. **Ayarlar:** Var.
- [ ] `AiUsageCursor` — Cursor (`CR`) yerel oturum/kota halkası, `5h`/`7d` ikili çubuğu ve satır içi `Refresh` düğmesi; Small modda `CR` + `%` halkası. **Tıkla:** Cursor odak kartlı popover. **Sağ tık:** Refresh, Ring mode. **Ayarlar:** Var.

> **Sorunlar / Notlar:**
> - 

---

## 4. Media & Controls (7)

- [ ] `Media` — Albüm kapağı, yeşil oynatılıyor noktası, parça/sanatçı, alt parça ilerleme çizgisi, satır içi önceki/oynat-duraklat/sonraki düğmeleri ve canlı WASAPI FFT görselleştirici; Small modda albüm kapağı + oynatma durum noktası + ilerleme çubuğu. **Tıkla:** Media Flyout açılır (düğmelere tıklayınca doğrudan oynatma kontrolü). **Tekerlek:** Ana ses (Shift+Tekerlek veya scroll-volume kapalıysa medya oturumu değiştirir). **Sağ tık:** Open player, Media controls, Switch media session, Prefer playing, Unpin. **Ayarlar:** Var.
- [ ] `Audio` — Ses seviyesi halkası ve yatay çubuk, Bluetooth kulaklık/cihaz adı + pil özeti ve mikrofon sessiz göstergesi, satır içi `Mute/Unmute` düğmesi; Small modda dairesel ses halkası + mikrofon uyarı noktası. **Tıkla:** Çıktı aygıtları, **Bluetooth & Wireless** cihaz adı + pil rozeti + **Connect / Disconnect**, **Mikrofon** susturma + seviye kaydırıcısı ve per-app mikser içeren gelişmiş Volume Flyout açılır. **Tekerlek:** Ana sesi ayarlar. **Sağ tık:** Mute/Unmute, Mute/Unmute microphone, Volume mixer & Bluetooth, Volume Presets (`25%`–`100%`), Bluetooth & devices, Sound settings, App volume & devices, Classic volume mixer. **Ayarlar:** Var.
- [ ] `Microphone` — Yeşil (açık) / kırmızı (sessiz) mikrofon rozeti, `Mic on` / `Mic muted` ve tıklama ipucu (`Click to mute` / `Click to unmute`); Small modda yeşil/kırmızı mikrofon rozeti ve durum noktası. **Tıkla:** Mikrofonu sessize alır / açar (Dynamic Island OSD bildirimli). **Sağ tık:** Mute/Unmute, Sound input settings, Microphone privacy.
- [ ] `QuickSettings` — Hızlı Ayarlar kartı (başlıkta `Vol %` / `Muted`, altında açık olanlar: `Night light · DND · Mic off`, hiçbiri yoksa `Quick settings`; durum noktaları); popover başlığında pil göstergesi + yüzde; Small modda birleşik `Wi-Fi` + ses ikonu ve durum noktası. **Tıkla:** Quick Settings popover'ı açılır (Wi-Fi ağı listesi & bağlanma, Bluetooth cihaz listesi, Night Light, DND, Cast, Uçak Modu, parlaklık/ses kaydırıcıları, tıklanabilir Mic hapı ve pil durumu). **Sağ tık:** Night Light, DND, Mute/Unmute audio, Wi-Fi/BT/Sound settings. **Ayarlar:** Var.
- [ ] `NightLight` — Gece Işığı (açıkken sıcak amber ay + `On · warm screen`, kapalıyken güneş + `Off`); Small modda sıcak amber parıltılı ay/güneş rozeti. **Tıkla:** Gece Işığını aç/kapa (OSD bildirimli). **Sağ tık:** Toggle Night Light, Night Light settings, Display settings.
- [ ] `DoNotDisturb` — Rahatsız Etmeyin (`Do not disturb` başlığı, üstü çizili zil ikonu + `On · alerts silenced` / `Off`); Small modda vurgulu üzeri çizili zil rozeti. **Tıkla:** Odak / Rahatsız Etmeyin modunu aç/kapa (OSD bildirimli). **Sağ tık:** Do Not Disturb, Focus assist, Notification settings.
- [ ] `KeyboardLayout` — Ön plandaki aktif pencerenin gerçek klavye düzeni tuş başlığı (`TUR`, `ENG`, …) + tam dil adı (`Türkçe`, `English`); Small modda tuş başlığı rozeti. **Tıkla:** Yüklü tüm klavye düzenlerini listeleyip anında değiştiren Keyboard Layout popover'ı açılır. **Tekerlek:** Klavye düzenleri arasında geçiş yapar. **Sağ tık:** Yüklü düzenler, Next layout, Language & keyboard settings.

> **Sorunlar / Notlar:**
> - 

---

## 5. Productivity (10)

- [ ] `Focus` — Pomodoro halkası, kalan süre, aşama/oturum noktaları (duraklatılınca `Paused · 2/4`) ve satır içi `Play/Pause` + `Skip/Reset` düğmeleri; Small modda faz renkli dairesel sayaç. **Tıkla:** Başlat/Duraklat, Atla, Sıfırla ve `15/3`–`50/10` hazır ayarlı canlı Focus popover'ı açılır. **Sağ tık:** Start/Pause, Skip phase, Reset, Focus Presets. **Ayarlar:** Var.
- [ ] `ScreenTime` — Günlük toplam ekran süresi, halka/çubuk ilerlemesi ve en çok kullanılan uygulama yüzdesi (dosya adı yerine uygulama adıyla: `VS Code · 52%`, popover'da `Chrome`, `Terminal`); Small modda dairesel kullanım halkası ve kompakt süre. **Tıkla:** 24 saatlik etkinlik çubuk grafiği, ilk 6 uygulama yüzde dökümü ve `Reset today` düğmeli Screen Time popover'ı açılır. **Sağ tık:** Reset today's screen time.
- [ ] `Todos` — Tamamlanma halkası, başlıkta sıradaki görev ve altında `2 left · 1 done` (hepsi bitince `All done`, boşken `Add a task`); Small modda halka + açık görev sayısı / `✓`. **Tıkla:** İlerleme çubuklu görev ekleme/tamamlama/silme Todos popover'ı açılır. **Sağ tık:** Clear completed tasks.
- [ ] `Notes` — Not defteri ikonu, başlıkta son not, altında `2 notes · 12:10`, aktif nokta; Small modda rozet + nokta. **Tıkla:** Tıklandığında panoya kopyalama destekli, ekleme/silme yapılabilen Quick Notes popover'ı açılır. **Sağ tık:** Copy latest note.
- [ ] `Calendar` — Güncel ayın gününü gösteren mini takvim sayfası, sıradaki `.ics` etkinliği, zamanı (`in 25m` / `at 16:38` / `Tomorrow 15:00` / `Thu 09:00`; süren etkinlikte `Now · 20m left`) ve canlı/yaklaşan renkli nokta; Small modda mini takvim yaprağı. **Tıkla:** Renkli durum çubuklu, yerel saat aralıklı ve canlı `Refresh` düğmeli Schedule popover'ı açılır. **Sağ tık:** Refresh calendar feeds. **Ayarlar:** Var.
- [ ] `RecentFiles` — Klasör rozeti, en son dosyanın adı ve zamanı (`widgets.md · 5m ago`; 30 sn'de bir arka planda yenilenir); Small modda vurgulu klasör simgesi. **Tıkla:** Son açılan dosyaları uzantı etiketi (PDF, RS…) ve zamanıyla listeleyip doğrudan açabilen + klasöre giden Recent Files popover'ı açılır. **Sağ tık:** Open Recent Files, File Explorer.
- [ ] `ActiveWindow` — Pencere çerçevesi içinde 2 harfli uygulama monogramı (`CO`, `CH`), uygulama adı (`VS Code` gibi ürün adıyla) ve sondaki uygulama adı atılmış pencere başlığı (boşken `Desktop · Nothing focused`); Small modda pencere monogram rozeti. **Tıkla:** Aktif pencereyi ekranı kapla / geri yükle yapar. **Sağ tık:** Maximize/Restore, Snap Left/Right, Next Monitor, Always on Top.
- [ ] `ClipboardQuick` — Pano metni dolu/boş durum rozeti, tek satıra katlanmış metin önizlemesi ve `31 chars · Win+V`; popover'da metin 5 satıra kadar sarılır; Small modda durum noktalı pano simgesi. **Tıkla:** Pano içeriği önizleme, `Win+V History`, `Clear` ve `Refresh` özellikli Clipboard popover'ı açılır. **Sağ tık:** Open Win+V, Clear clipboard, Clipboard settings.
- [ ] `Screenshot` — Kamera vurgulu yakalama rozeti, `Screenshot` başlığı ve `Win+Shift+S` özeti; Small modda kamera ikonu. **Tıkla:** Bölgesel ekran görüntüsü alma (`Win+Shift+S`) başlatır. **Sağ tık:** Capture region, Open Snipping Tool, Open Screenshots folder.
- [ ] `PowerToys` — Gerçek PowerToys logosu ve bağlantı / Always Awake yeşil durum noktası (`Tools & shortcuts` / `Always Awake on` / `Not installed`); Small modda PowerToys logosu + durum noktası. **Tıkla:** FancyZones, Color Picker, Text Extractor (OCR), Screen Ruler, Workspaces, Always on Top, kalıcı ayarlı **Always Awake** (ekranı/sistemi uyanık tut, yeniden başlatmalarda hatırlanır) ve PowerToys açılışını içeren 2×4 PowerToys Hub popover'ı açılır. **Sağ tık:** Tüm araç kısayolları, Always Awake ve Open PowerToys.

> **Sorunlar / Notlar:**
> - 

---

## 6. Developer & Finance (5)

- [ ] `Crypto` — Binance 24h canlı fiyat özeti (`BTC $94,250`, altında sıradaki coinler `ETH $3,420 · SOL $214.50`), coin'in kendi logosu (BTC/ETH/SOL/USDT/DOGE; diğerleri için coin ikonu) ve sağda `+3.4%` / `-1.2%` değişim hapı; Small modda coin kodu + 24s `%`. **Tıkla:** 24 saat Low–High aralıklı ve canlı `Refresh` düğmeli Crypto Markets popover'ı açılır. **Sağ tık:** Refresh prices, Binance Markets. **Ayarlar:** Var.
- [ ] `Currency` — Frankfurter canlı döviz kuru dönüşümü (`100 USD → TRY` / `3,485.00 TRY`); Small modda kaynak birim + dönüştürülmüş değer. **Tıkla:** Çift yönlü birim kuru, `1/10/100/1000` miktar çipleri, **`Swap ⇄`** ve `Refresh` özellikli Currency Converter popover'ı açılır. **Sağ tık:** Swap currencies, Refresh rate. **Ayarlar:** Var.
- [ ] `GitHubActivity` — GitHub logosu, `@kullanıcı` ve `14 events · 6 pushes` özeti (kullanıcı adı yoksa `Set a username`); Small modda etkinlik rozeti ve durum noktası. **Tıkla:** Son 6 herkese açık etkinliği (`PUSH`/`PR`/`ISSUE`, depo ve tarih) listeleyen GitHub Activity popover'ı açılır. **Sağ tık:** Refresh activity, Open GitHub profile. **Ayarlar:** Var.
- [ ] `ColorPicker` — Canlı pano renk önizleme dairesi (panoda renk varsa `#1D6B57 · Copied · click to pick`, yoksa `Color picker · Click to pick`); Small modda renkli örnekleme halkası. **Tıkla:** PowerToys kuruluysa Color Picker'ı açar; yoksa 2 saniyelik imleç altı renk örnekleme yapıp panoya ve renk geçmişine ekler. **Sağ tık:** Pick color now (2s), PowerToys Color Picker, Son seçilen renkler popover'ı.
- [ ] `CustomScript` — Durum renkli (`state`/`color`) halka veya rozet, 1-2 satır betik çıktısı (hata verirse `Failed · <hata>`, eski ilerleme gizlenir; komut yoksa `Set a command`), isteğe bağlı alt ilerleme çubuğu ve satır içi **`Run` (`↻`)** düğmesi; Small modda halka/durum noktası. **Tıkla:** Durum rozetli, ilerleme çubuklu, komut önizlemeli ve `Run Now` / `Copy AI Prompt` düğmeli Custom Script popover'ı açılır. **Sağ tık:** Run script now, Copy output, Copy AI prompt. **Ayarlar:** Var.

> **Sorunlar / Notlar:**
> - 

---

## 7. Çoklu Özel Betik Widget'ları (`custom:*`)

- [ ] **Özel Widget Ekleme / Yönetme:** Ayarlardan birden fazla özel betik widget'ı oluşturma (PowerShell/CMD vb., Poll/Stream modu, özel genişlik, ikon, tıkla/sağ tık komutları, popover önizlemesi).

> **Sorunlar / Notlar:**
> - 

---

## 8. Ortak Widget Kontrolleri (Genel)

- [ ] **Boyut (Size):** Sağ tık → `Size` → `Small (icon only)` / `Medium` geçişi ve yeniden başlatmada kalıcılık.
- [ ] **Yoğunluk (Density):** Global ve widget bazlı `Auto` / `Compact` / `Full` modları.
- [ ] **Sürükle-Sırala:** Dock üzerindeki widget'ları fareyle sürükleyerek yeniden sıralama ve kaydetme.
- [ ] **Sağ Tık Menüsü:** `Widget settings…` ve `Remove widget` eylemleri.
- [ ] **Yerleşim & Görünüm:** Yatay (Bottom/Top) ve dikey (Left/Right) dock görünümü, Dark / Light tema kontrastı, yüksek DPI (%125/%150) keskinliği.
- [ ] **Dynamic Island & Top Bar:** Widget'ları Dynamic Island veya Top Bar'a atayıp görüntüleme.

> **Sorunlar / Notlar:**
> - 
