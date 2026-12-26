# EvoShift TCU — Türkçe Kullanım Kılavuzu (v1.0.0)

**EvoShift TCU** için adım adım Türkçe kurulum, ince ayar ve sorun giderme rehberi.

- Ana sayfa: [README](../README.md) · English guide: [User Guide](USER_GUIDE.md)

> **Not:** Uygulama içi arayüz İngilizcedir. Aşağıda sekme ve buton adları kolay eşleştirme için orijinal İngilizce halleriyle `` `böyle` `` yazılmıştır.

---

## 1. Assetto Corsa EVO İçinde Zorunlu Ayarlar

EvoShift TCU'yu kullanmadan önce oyun içinde şu 4 ayarı kontrol et:

1. **Assists → `Automatic Gearbox`:** Mutlaka **`OFF`** yap. Açık kalırsa oyun ve EvoShift aynı anda vites atar (çift vites / çakışma olur).
2. **Assists → `Automatic Clutch`:** Gamepad veya klavye ile oynuyorsan **`ON`** yap. (Debriyaj pedalı olan direksiyon kullanıcıları isterse kapalı tutabilir.)
3. **Video → Display Mode:** **`Borderless Windowed`** seç. Tam ekran (*Exclusive Fullscreen*) modunda oyun içi şeffaf HUD görünmez.
4. **Controls & Setup → Shift Keys:** Online modda chat'e harf yazılmaması için **`X` / `Z`** yerine **`Preset: PgUp / PgDn`** veya **`Preset: F13 / F14`** kullanmanı öneririz. **`F13` / `F14`** için oyun içi tuş atama ekranında **`Send Up (3s)` / `Send Down (3s)`** butonlarıyla 3 saniye içinde otomatik atama yapabilirsin.

---

## 2. Başlatma Yöntemleri

### Yöntem A: Steam Otomatik Başlatma *(Önerilen — Sıfır CMD Ekranı)*
1. `evoshift-tcu.exe` dosyasını bir kez aç ve **`Controls & Setup`** sekmesine geç.
2. **Steam Auto-Launch** bölümündeki kopyala butonuna tıkla (şu satır kopyalanır):
   ```text
   "C:\tam\yol\evoshift-tcu.exe" --minimized --auto-exit -- %command%
   ```
3. Steam'de **Assetto Corsa EVO → Özellikler → Genel → Başlatma Seçenekleri** kutusuna yapıştır.

Bu parametreler ne yapar?
- `--minimized` (veya `--tray`): Uygulamayı **ekran dışında gizli** başlatır, görev çubuğunda kalabalık yapmaz. Oyuna girdiğinde HUD normal şekilde görünür.
- `--auto-exit`: AC EVO kapandıktan **5 saniye sonra** (ya da oyun hiç bağlanmazsa **180 saniye sonra**) EvoShift TCU'yu otomatik kapatır.
- `-- %command%`: Oyunu doğrudan Rust içinden başlatır; açılışta **hiç CMD penceresi çıkmaz**.

### Yöntem B: Bağımsız Çalıştırma
`evoshift-tcu.exe` dosyasına doğrudan çift tıklayabilirsin. Bu durumda ana pencere görünür şekilde açılır.

### Ana Pencereyi Gösterme / Gizleme
- İstediğin zaman **`F10`** tuşuna basarak ana pencereyi açıp kapatabilirsin.
- Üst başlıktaki **`Hide (F10)`** pencereyi gizler (TCU ve HUD çalışmaya devam eder); **`Quit`** uygulamayı tamamen kapatır.
- Uygulama arka planda gizli çalışırken `evoshift-tcu.exe`'ye tekrar çift tıklarsan ikinci bir kopya açılmaz; mevcut gizli pencere öne getirilir.

---

## 3. Varsayılan Tuşlar ve Kontrolcü Ayarları

| İşlev | Varsayılan Tuş | Açıklama |
| :--- | :--- | :--- |
| **Sürüş Modu / Manuel Çıkış (Gamepad)** | **`L3`** *(Sol analog tık)* | XInput salt-okunur algılama (`Off`, `R3`, `L3`, `L3+R3`, `Back`, `Back+RB`, `D-Pad Right`) |
| **Sürüş Modu / Manuel Çıkış (Direksiyon / HID)** | **Atanmamış** *(`Bind Button`)* | Logitech, Thrustmaster, Fanatec, Moza, Simucube, Simagic vb. tüm USB kontrolcülerde 128+ buton desteği |
| **Sürüş Modu / Manuel Çıkış (Klavye)** | **`Insert`** | AC EVO'nun kullanmadığı, TR/EN klavye ve laptoplarla uyumlu güvenli tuş |
| **TCU Aç / Kapa** | **`F8`** | Otomatik vites ile `OFF (MANUAL)` arasında geçer |
| **Mini HUD Göster / Gizle** | **`F9`** | Oyun içi mod göstergesini açıp kapatır |
| **Ana Pencereyi Göster / Gizle** | **`F10`** | Gizli kontrol panelini açıp kapatır |
| **Gönderilen Vites Tuşları** | **`X` / `Z`** | AC EVO varsayılan vites yükselt / düşür tuşları |

> **İpucu:** Mod döngüsü **`ECO → COMFORT → SPORT → TRACK → MANUAL → ECO`** şeklinde döner (istersen `Tuning & Profiles` altından `Include MANUAL in Mode Button cycle` işaretini kaldırarak `MANUAL`'ı döngüden çıkarabilirsin). **`AUTO-SYNC`** modunu ana penceredeki üst mod çubuğundan seçebilirsin.

### Giriş Tipi (`Input Style`) ve Tuş Gönderme
**`Controls & Setup`** sekmesinde kendi kontrolcüne göre seç:
- **`Auto`** *(0.13 s)*: Genel amaçlı dengeli yumuşatma.
- **`Wheel & Pedals`** *(0.08 s)*: Lineer pedallar için en keskin tepki.
- **`Gamepad`** *(0.13 s)*: Tetik tuşu titremelerini yumuşatır, kickdown'ı canlı tutar.
- **`Keyboard`** *(0.22 s)*: `0/100%` ani bas-çekleri yumuşatarak yanlış kickdown'ı önler.

Bir sistemde `VK + ScanCode (Recommended)` vites atmazsa **`ScanCode Only (DirectInput)`** seçeneğini dene.

---

## 4. Sürüş Modları ve Şanzıman Karakterleri

### 5 Sürüş Modu
- **`ECO`**: Erken vites büyütür (`%28–%84` devir), fren küçültmesi sakindir (`≥ %65` fren), yumuşak kickdown kapalıdır, `2.40 s` yön-değişim kilidi ve ekstra kararlılık/avlanma koruması uygular.
- **`COMFORT`**: Günlük dengeli sürüş (`%34–%90` devir), gaz sıfırken süzülerek büyütmeye izin verir (`1.45 s` aralıklı), orta agresiflik (`%5–%72`).
- **`SPORT`**: Vitesi kararlı tutar (`%60–%96` devir), gaz sıfırken vites büyütmeyi engeller, fren altında erken ve seri küçültür (`≥ %22` fren, `%68` hedef devir, `125 ms` seri küçültme aralığı).
- **`TRACK`**: Pist odaklı agresif harita (`%78–%98` devir), yüksek agresiflik tabanı (`%90–%100`), sert fren küçültme (`≥ %14` fren, `%82` hedef devir, `85 ms` seri küçültme aralığı), `%94` devir altında overdrive viteslerini kilitler ve adaptif öngörülü `dRPM/dt` erken büyütme kullanır.
- **`MANUAL`**: Düz vitesli (manuel) araçlar için **sıfır otomatik vites** modudur; arka planda oran, tork/boost eğrisi, rölanti ve tutunma öğrenimine devam eder. **`Remember last Drive Mode per car`** açıkken her araç için son seçtiğin mod otomatik hatırlanır!
- **`AUTO-SYNC`**: AC EVO'nun aktif araç içi performans modunu otomatik takip eder (`SPORT+`, `MDM`, `M TRACK`, `CORSA` → `TRACK`; `SPORT` → `SPORT`; `STRADA`, `NORMAL`, `COMFORT` → `COMFORT`; `WET`, `RAIN`, `ECO` → `ECO`). Eşleşmeyen modlarda `Auto-Sync Fallback` ayarına döner.

### 4 Şanzıman Karakteri (`Tuning & Profiles`)
EvoShift TCU bir aracı ilk sürdüğünde isim, vites sayısı ve redline bilgisinden uygun karakteri otomatik tahmin eder (kayıtlı ayarını asla ezmez):
- **`Modern DCT (PDK / F1)`**: Anlık tepki, sıkı histerezis (Porsche, Audi R8, Ferrari, McLaren, GT-R vb.)
- **`Sport AT (ZF 8HP)`**: Akıcı ama kararlı vites (BMW M, AMG GT 63 / C63, Giulia, Supra ve 8+ vitesli araçlar)
- **`Classic AT / SMG`**: Daha sakin tempo, geniş vites aralığı (klasik araçlar veya ≤ 5 vitesli araçlar)
- **`Race Sequential (GT3)`**: Yarış odaklı en hızlı geçişler (GT3, GT4, Cup, Challenge, Corse, LMS)

`TRACK` ve `SPORT` modlarında `Sport AT` araçlar bile Drivelogic tarzı daha keskin gecikme ve histerezis ayarlarına geçer; `ECO` modunda ise daha yumuşak ve kararlı davranış devreye girer.

### Araç Bazlı İnce Ayar
- **`RPM Offset (-%10 .. +%10)`**: İlgili aracın vites atma devir eğrisini komple aşağı/yukarı kaydırır.
- **`Corner Sensitivity (0.5 .. 1.5)`**: Yükselttikçe viraj içi vites kilidi daha erken devreye girer.
- **`Adaptive Car Learning` (Aç/Kapa):** Varsayılan olarak açıktır. Kapatırsan sistem sabit mod eğrileriyle çalışır; yalnızca vites düşürme over-rev güvenliği için dişli oranı öğrenimi açık kalır.
- **`Auto-Learned Vehicle Adaptation` (Kendiliğinden Öğrenme):** Her araç için rölanti devrini, tepe tork/güç noktasını, turbo spool devrini, gerçek vites geçiş süresini (ms) ve yanal/fren G tutunma zarfını otomatik öğrenip tüm modları o araca göre adapte eder. **`Reset Learned Data for This Car`** yalnızca öğrenilen verileri sıfırlar, hatırlanan araç modunu (`preferred_mode`) korur.

---

## 5. Oyun İçi HUD (Design C) ve Taşıma

**`Controls & Setup`** içinden iki stil seçilebilir:
- **`AC EVO Add-on (Compact Pills)`** *(Varsayılan — Design C)*: Arka planı tamamen şeffaf, ön eksiz mod rozeti (`ECO`, `COMFORT`, `SPORT`, `TRACK`, `AUTO-SYNC`) ve 3 canlı agresiflik çubuğu.
- **`Classic Full Card`**: Vites, devir çubuğu ve durum etiketli daha büyük kart.

### HUD Konumlandırma
1. **`F10`** ile ana pencereyi aç.
2. **`Controls & Setup`** sekmesinde **`Unlock HUD Drag`** kutusunu işaretle.
3. HUD'u fareyle sürükleyip AC EVO göstergesinin yanına bırak (oyun odağı bozulmadan çalışır).
4. Hassas hizalama için **`X` / `Y` piksel butonlarını** kullan.
5. İşin bitince **`Unlock HUD Drag`** işaretini kaldır; böylece tıklamalar oyunun içine geçer ve konum otomatik kaydedilir.
6. İstersen **`Show adaptation indicator on HUD`** ayarını kapatabilirsin (varsayılan açık: yeni araçta öğrenme bitene kadar köşede 4 px minik nefes alan nokta görünür, kalibre olunca 1 sn hafif parlayıp tamamen kaybolur; `Classic Full Card`'da `LEARN %` / `OPT` yazar).

---

## 6. Manuel Müdahale (`M`), Kalkış Asistanı ve Kokpit Sesleri

- **Akıllı Geçici Manuel (`M`):** Kulakçığınla veya tuşunla kendi vitesini attığında EvoShift bunu algılar (`0.55 s` onay süresi + `0.60 s` geç vites koruması sayesinde sahte manuel tetiklemez) ve **`OVERRIDE M`** moduna geçer.
  - **Tek Tıkla Anında Çıkış:** Manueldeyken mod tuşuna (`L3` / `Insert` / direksiyon tuşu) **1 kez basınca** mod değiştirmeden **anında Auto'ya döner**.
  - **3 Davranış (`Tuning & Profiles` → `Manual Override Policy`):**
    - **`Smart Temporary (PDK / ZF)`** *(varsayılan, `5.0 s`)*: Sadece viraj, fren (`≥ %25`) veya patinajda duraklar — **düzlükte tam gazda donmaz!** Süre dolunca, tam durunca (`< 5 km/h`, `1.5 s`) veya sakin sabit sürüşte (`3.0 s`) otomatik Auto'ya döner.
    - **`Hold Until Return (Sector M)`**: Sen mod tuşuna basana veya tam durana kadar manuelde kalır.
    - **`Off (Brief 1.5s Hold)`**: Sadece `1.5 s` kısa koruma uygular, ardından Auto devam eder.
  - **Design C HUD'da:** Manueldeyken alttaki 3 çizgi yerine kalan süreyi gösteren ince akıcı geri sayım çubuğu görünür.
  - İsteğe bağlı **`Redline Guard` (%97.5)** ve **`Anti-Stall Guard` (%13)** açıkken motoru korur.
- **Boştan 1. Vitese Kalkış:** Araç `Neutral` ve duruyorken (`< 5 km/h`, fren `< %15`) gaza `%20` üstünde `0.15 s` basarsan otomatik olarak 1. vitese alır.
- **Sentetik Kokpit Sesleri:** Harici ses dosyası gerektirmez, bellek içi 44.1 kHz olarak `winmm.dll` ile çalar (`ECO` 520 Hz, `COMFORT` 660 Hz, `SPORT` 820 Hz, `TRACK` 920+1180 Hz çift ton, `AUTO-SYNC` 740 Hz, `MANUAL` 580→420 Hz çift ton, `OFF`/`OVERRIDE` 440 Hz). İstemezsen **`Controls & Setup`** içinden kapatabilirsin.

---

## 7. Telemetri Kaydı ve Test Özeti Paylaşımı

**`Diagnostics & Recorder`** sekmesinden:
- **Start Recording** ile **20 Hz + olay bazlı** JSONL kaydı başlatabilirsin (`recordings/`).
- Kayıt durduğunda yanında otomatik **`*_summary.txt`** dosyası oluşur.
- **`Copy Test Summary`** butonuyla kısa test özetini panoya kopyalayıp inceleme veya hata raporu için paylaşabilirsin.

---

## 8. Sık Karşılaşılan Sorunlar

| Sorun | Sebep ve Çözüm |
| :--- | :--- |
| **Veriler akıyor ama kendi vites atmıyor** | 1. AC EVO penceresi önde ve odaklı olmalı.<br>2. AC EVO **Yönetici (Admin)** olarak çalışıyorsa Windows UIPI tuş gönderimini engeller — oyunu normal aç veya yetki seviyesini eşitle.<br>3. Oyun içi **Shift Up/Down** tuşlarının **`X` / `Z`** ile eşleştiğini doğrula.<br>4. Gerekirse **`ScanCode Only (DirectInput)`** modunu dene. |
| **Çift vites atıyor / vitesi geri alıyor** | Oyunda **Assists → `Automatic Gearbox`** ayarını **`OFF`** yap. Açıkken uygulamada kırmızı `AUTO-SHIFT ON` uyarısı görünür. |
| **HUD oyunda görünmüyor** | AC EVO'yu **`Borderless Windowed`** moduna al ve **`F9`** ile HUD'un açık olduğunu kontrol et. |
| **HUD fareyle taşınmıyor** | **`F10`** → **`Controls & Setup`** → **`Unlock HUD Drag`** aç, taşı, sonra tekrar kapat. |
| **Mod değiştirme tuşu çalışmıyor** | Varsayılan gamepad tuşu **`L3`**, klavye tuşu **`Insert`**. **`Controls & Setup`** içinden atamayı kontrol et. |
| **Bir araç garip vites atıyor** | **`Tuning & Profiles`** sekmesinde **`Reset Learned`** butonuna basıp aracın oranlarını ve güç eğrisini sıfırdan öğrenmesini sağla. |
| **EV araçta veya pitte vites atmıyor** | Güvenlik kilidi gereği beklenen durumdur (`EV STANDBY`, `PIT BOX`, `REPLAY`, `PAUSED`, `MENU`, `AI ACTIVE`, `ENGINE OFF`, `LOCKED`, `REVERSE`). |
| **Windows SmartScreen uyarısı verdi** | Bağımsız açık kaynak imzasız `.exe` olduğu içindir. **Ek bilgi → Yine de çalıştır** diyebilir, `SHA256SUMS.txt` dosyasını PowerShell'de `Get-FileHash -Algorithm SHA256 .\evoshift-tcu.exe` ile doğrulayabilir veya kaynak koddan derleyebilirsin ([SECURITY.md](../SECURITY.md)). |
