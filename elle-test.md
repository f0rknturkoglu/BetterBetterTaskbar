# Elle Test Listesi

Burada sadece **henüz denenmemiş** maddeler var. İşaretlediğin maddeler listeden çıkarıldı.

Her madde: **ne yapacaksın → ne olmalı**. Sorun görürsen maddenin altına not düş.

---

## 1. Bu tur eklenenler / düzeltilenler

- [ ] **Genel tepki hızı:** Dock'taki tıklamalar (ses widget'ı → mikser, widget kartları, menü komutları) artık anında işleniyor. Önceden 1 saniyeye kadar gecikebiliyordu. Mikser, ses OSD'si, kilit tuşu bildirimi ve Up Next daha çabuk gelmeli.
- [ ] **Mikser anlık:** Mikserde / ses widget'ında tekerlek çevir → çubuk ve yüzde gecikmesiz değişir.
- [ ] **Ses OSD anlık:** Ses tuşları → OSD tuşa basar basmaz görünür, değer hemen güncellenir.
- [ ] **Win+1..0:** Win+1 → dock'taki 1. uygulama öne gelir (açık değilse açılır), tekrar Win+1 → küçülür. Sıra dock'ta gördüğün sırayla aynı (sürükleyip değiştirdiysen o sıra). Başlat menüsü **açılmaz**.
- [ ] **App sağ tık menüsü:** Uygulama ikonuna (veya iki ikonun arasındaki boşluğa) sağ tık → en üstte uygulamanın adı yazan, sadece o uygulamaya ait menü açılır (Dock alt menüsü yok). Dock ayarları boş alana sağ tıkla açılır.
- [ ] **Medya akışı:** Medya widget'ına tıkla → medya kontrolleri açılır. Kontrollerin üstünde düğme olmayan bir yere (kapak, şarkı adı) tıkla → şarkıyı çalan uygulama öne gelir, kontroller kapanır. Widget'a sağ tık → "Open player" hâlâ doğrudan uygulamaya gider.
- [ ] **Tray uygulamaları:** ^ tray popup'ında bir uygulamaya tıkla → penceresi öne gelir. Pencere zaten öndeyse tekrar tıklayınca küçülür. Penceresi olmayan (sadece tray'de duran) uygulamalarda pencere açılır.
- [ ] **Timer sesi:** `timer 1` → bitince Windows alarm sesi çalar (Alarm01), "Timer finished" bildirimi çıkar. Windows ses düzeni "Ses yok" olsa bile çalmalı.
- [ ] **Kart renkleri:** Dark ve Light temada hava durumu / sistem / saat / depolama / to-do kartları, medya kontrolleri, mikser ve tray popup'ı dock ile aynı tonda.
- [ ] **Açılır liste arka planı:** Dark temada Ayarlar → Interface font listesi koyu arka planlı ve okunaklı.
- [ ] **Night light ay/güneş:** Night Light widget'ı gece ışığı açıkken ay, kapalıyken güneş gösterir.
- [ ] **Widget boyutu:** Herhangi bir widget'a sağ tık → Size → "Small (icon only)" → widget sadece ikon kalır (Night Light için ay/güneş; tıklayınca mod değişir). Size → Medium → eski haline döner. Yeniden başlatınca da kalır.
- [ ] **Up Next / kilit tuşu animasyonu:** Biraz daha hızlı (girişte 140 ms, çıkışta 110 ms). Gecikmeli gelmemeli.

## 2. Önceki turdan kalanlar

- [ ] **Uygulama sesi:** Mikserde bir uygulama satırında tekerlek → o uygulamanın sesi de algısal adımlarla değişir.
- [ ] **Medya kontrolleri hızlı kapanır:** Medya flyout'unun üstüne gel, sonra fareyi çek → ~0.5 sn içinde kapanır.
- [ ] **Win tuşu:** Otomatik gizlemede Win tuşu dock'u gösterir.

## 3. Diğer widget tıklamaları

- [ ] **Focus / Stopwatch / Countdown:** Tıkla başlat/duraklat. (Biten Countdown'a tıklayınca baştan başlar.)
- [ ] **Mikrofon:** Tıkla → mikrofon sessize alınır / açılır.
- [ ] **Diğerleri:** Brightness (tekerlek/tıklama), VirtualDesktops, ActiveWindow, Clipboard (Win+V), RecentFiles, Notifications, OSK, UsbEject, PowerMenu, Notes (başlatıcı açılır).
- [ ] **Takvim:** Ayarlara bir .ics adresi gir → Calendar widget'ı sıradaki etkinliği gösterir.
- [ ] **Bluetooth pil:** Bluetooth kulaklık/mouse bağlıyken BluetoothBattery widget'ı pil yüzdesini gösterir.

## 4. Sistem senaryoları

- [ ] **Explorer yeniden başlatma:** Görev Yöneticisi → Windows Gezgini → Yeniden başlat → dock yerinde kalır, Windows görev çubuğu tekrar gizlenir.
- [ ] **Monitör değişikliği:** Monitör tak/çıkar veya çözünürlük değiştir → dock doğru yere oturur.
- [ ] **DPI:** Ayarlar → Ekran → Ölçek'i %125 ve %150 yap → dock, flyout'lar, ayarlar doğru boyutta; tıklamalar doğru yere gider; köşelerde çerçeve yok.
- [ ] **Otomatik başlatma:** Bilgisayarı yeniden başlat → BetterTaskbar kendiliğinden açılır.
- [ ] **Restore & Quit:** Sağ tık → "Restore Native Taskbar & Quit" → Windows görev çubuğu geri gelir.
- [ ] **Repair:** Ayarlar → General → "Repair / Re-Sync Native Taskbar Now" çalışır.
- [ ] **Profiller ve yedek:** Ayarlar → Profiles → bir profil kaydet, değiştir, geri yükle. "Export Full Backup" masaüstüne zip oluşturur.
- [ ] **Dil:** Türkçeye geç → (bilinen eksik: ayar satırları hâlâ İngilizce).
- [ ] **Uygulama filtresi:** Medya oturumlarında whitelist/blacklist doğru süzüyor.
