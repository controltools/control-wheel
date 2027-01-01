# Control Wheel

Windows için hafif bir dinamik ada. Ekranın üst ortasında küçük durur, fareyi üstüne getirince açılır, çekince küçülür. Az önce kapandıysa kaldığı sayfadan sürer, şarkı çalıyorsa Müzik sayfasında, yoksa ana sayfada açılır. Tek dosyadır, kurulum gerektirmez, hesap istemez.

*A lightweight Dynamic Island style bar for Windows, written in Rust. The interface is in Turkish and English: Ada ayarları (Island settings) > Ekler (Extras) > Dil (Language).*

![Ana sayfa](resimler/ana.png)

- **Az bellek:** küçükken ada yaklaşık 2–4 MB, yanındaki nöbetçi süreç yaklaşık 5 MB kullanır.
- **Boşta iş yapmaz:** beklerken işlemci kullanmaz, tam ekran oyunda gizlenir. Adayı çizmek için ekran kartını kullanmaz.
- **Reklam ve izleme yoktur.** İnternete ne gittiği aşağıda tek tek yazar.

## Kurulum

1. [Son sürümden](https://github.com/controltools/control-wheel/releases/latest) `Control-Wheel.exe` dosyasını indir.
2. Dosyayı kalıcı duracağı bir klasöre koy (örneğin Belgeler) ve çalıştır. "Windows ile başlat" açılırsa dosyayı bu yerden başlatır.
3. Program henüz imzalı olmadığı için Windows "Bilgisayarınız korundu" diyebilir. Dosyayı bu sayfadan indirdiysen **Ek bilgi > Yine de çalıştır** ile açabilirsin.

Her sürümün yanında `SHA256.txt` vardır. İndirdiğin dosyanın aynı olup olmadığına şöyle bakılır:

```powershell
Get-FileHash .\Control-Wheel.exe
```

Sürümleri GitHub, buradaki koddan kendisi derler.

### Güncelleme

Yeni sürüm çıkınca ada "Yeni sürüm hazır" der. **Güncelle** düğmesine basınca dosya indirilir, GitHub'ın bildirdiği SHA-256 özetiyle karşılaştırılır ve ada birkaç saniyede yeni sürümle açılır. Ayarlar, favoriler ve notlar kalır.

- Sen basmadan hiçbir şey kurulmaz. Ekran kaydı, telefon bağlantısı ya da geri sayım sürerken de ada kapanmaz.
- Yeni sürüm açılamazsa eskisi kendiliğinden geri gelir.
- Elle bakmak için: Ada ayarları, Genel, "yenisine bak". Haber verme de aynı yerden kapatılır.
- Program yazılamayan bir klasördeyse (örneğin `Program Files`) yalnızca indirme sayfası açılır.

### Kaldırma

Ada ayarlarında "Windows ile başlat"ı ve açtıysan "Claude Code"u kapat, **Çık** de, exe dosyasını ve `%LOCALAPPDATA%\Control Wheel` klasörünü sil.

## Sayfalar

| Sayfa | İçinde |
|---|---|
| Ana sayfa | Hava durumu, disklerin ve belleğin boş yeri, 5 / 15 / 25 / 60 dakikalık zamanlayıcı, sıradaki iş, "tatil 12 mayıs" gibi yazılan günlere kalan gün |
| Müzik | Kapak, şarkı adı, geri / oynat / ileri, ilerleme, ses, istenirse sözler; birkaç program çalıyorsa noktalarla geçiş |
| Uygulamalar | Programlar, favoriler, klasörler. Sağ tıkla "Toplu açmaya ekle" denen programlar tek düğmeyle birlikte açılır. Arama kutusu dosya ve Windows ayarı da bulur, hesap yapar, web'de arar |
| Yapay zekâ | 14 site; aynı adla kurulu program varsa o açılır |
| Takvim | Ay görünümü, "yarın 9:30 dişçi" gibi yazılan anımsatıcılar, istenirse .ics adresinden takvim; çevrimiçi toplantılarda "Katıl" düğmesi |
| Notlar | Serbest not alanı ve yapılacaklar listesi |
| Dosya rafı | Dosyayı adaya sürükle, başka klasöre geçince oradan sürükleyip bırak (kopyala ya da taşı). "Son inenler" İndirilenler klasöründeki en yeni dosyaları gösterir, onlar da sürüklenir. "Telefon", raftaki dosyaları QR kodu okutan telefona verir, telefondan gelenleri İndirilenler klasörüne kaydeder; iki yöne yazı da geçer |
| Dönüştür | Resim, ses, video ve PDF dönüştürme; son ekran görüntüleri |
| Araçlar | Bilgisayarı süre sonunda kapatma ya da uyutma, ekrandan yazı alma, renk seçme, internet testi, ekran kaydı, kopyalanan linki telefona QR kodla geçirme |
| Duvar kağıdı | Günün resmi ve hazır bölümler, "Eskisi" ile geri alma, istenirse her gün yeni resim |
| Görevler | İşlemci, bellek, ekran kartı, disk, internet; programları sonlandırma |
| Ekran süresi | Hangi programda ne kadar kalındığı |
| Pano | Kopyalanan yazı, resim ve dosyalar; arama, sabitleme, tek tek silme |
| Bildirimler | Windows'a gelen son bildirimler |
| Hızlı ayarlar | Ses ve program karıştırıcısı, ses çıkışı, parlaklık, Wi-Fi, Bluetooth, gece ışığı, koyu tema, mikrofon ve diğerleri |

| | |
|---|---|
| ![Müzik](resimler/muzik.png) | ![Takvim](resimler/takvim.png) |
| ![Araçlar](resimler/araclar.png) | ![Görevler](resimler/gorevler.png) |
| ![Telefon](resimler/telefon.png) | ![Hızlı ayarlar](resimler/ayarlar.png) |

Resimlerdeki bilgiler örnektir.

Sayfa değiştirmek için üstteki simgelere tıkla ya da simgelerin üstünde tekerleği çevir. Ada, tam ekran oyun ve videoda tamamen gizlenir.

Küçük adada çalan şarkının kapağı, ses değişince düzeyi, Bluetooth aygıtı bağlanınca adı görünür. İndirme bitince dosya çıkar, tutulup istenen yere sürüklenir. Oyun kapanınca ne kadar oynandığı ve bu arada kaç bildirim geldiği yazar (en az 5 dakikalık oyunlarda). Bir program mikrofonu kullanırken turuncu, kamerayı kullanırken yeşil nokta yanar; ada açılınca programın adı sağ üstte yazar. Dizüstünde fişe takınca, çıkarınca, pil %20'ye ve %10'a inince, Caps Lock'a basınca kısa bir haber çıkar. Gelen bildirime tıklayınca onu gönderen program açılır. Mikrofonu sürekli açık tutan ses sürücüsü programları (SteelSeries Sonar gibi) sayılmaz. Süre dolunca ve anımsatıcılarda "5 dk ertele", bağlantısı olan toplantılarda "Katıl" düğmesi çıkar.

Kapatma zamanlayıcısı son dakikada, tam ekranda bile sessizce haber verir ve vazgeçilebilir. Kaydedilmemiş işi olan program varsa Windows sorar, zorla kapatılmaz. Süre bilgisayar uykudayken geçerse iptal olur; ada kapatılırsa zamanlayıcı da silinir.

Oyun modu başta kapalıdır. Açılınca, oyuna girildiğinde seçilen programların sesi kısılır ve gece ışığı kapanır; oyundan çıkınca hepsi eski haline döner. Bilgisayar oyun sırasında birden kapanırsa sesler bir sonraki açılışta geri yüklenir.

Ekran kaydı bir alanı ya da bir ekranın tamamını MP4 olarak Videolar klasörüne yazar. Ses olarak bilgisayarın sesi, istenirse mikrofon da kaydedilir. Kayıt sürerken küçük adada kırmızı nokta ve süre durur, ada videoda görünmez. Sıkıştırmayı ekran kartı yapar; ekran kartı yapamıyorsa kayıt saniyede 30 kareye iner. Diskte 500 MB'tan az yer kalınca kayıt durur.

Birden çok monitör varsa ada ana ekranda, seçilen ekranda ya da farenin olduğu ekranda durur. Klavye kısayoluyla da açılıp kapanabilir; kısayol başta kapalıdır. Arayüz Türkçe ya da İngilizcedir, ilk açılışta Windows'un diline bakılır; İngilizcede "tomorrow 9:30 dentist" gibi cümleler anlaşılır.

Bunlar, renk, gizlenecek sekmeler ve diğer seçenekler hızlı ayarlardaki **Ada ayarları**ndadır. Kısayol, ekran ve dil "Ekler" bölümündedir.

## Claude Code

Ada ayarları, Ekler, "Claude Code" açılınca [Claude Code](https://claude.com/claude-code)'un izin istekleri adada görünür: **İzin ver**, **Reddet** ya da **Terminalde yanıtla**. İşi bitince de haber çıkar. Başta kapalıdır.

- Açınca Claude Code'un `settings.json` dosyasına iki kanca eklenir, kapatınca yalnızca bunlar silinir. Dosyanın önceki hali kayıt klasöründe `claude-ayar-yedek.json` adıyla durur.
- Terminal zaten öndeyse ada karışmaz. Bir dakika yanıt verilmezse, ada kapalıysa ya da istek adaya sığmayacak kadar uzunsa izin terminalde verilir; kendiliğinden hiçbir şeye izin verilmez.
- Program dosyasını silmeden önce bu ayarı kapat, yoksa kanca olmayan dosyayı arar.
- Hepsi bu bilgisayarın içinde olur, ada internete bir şey yollamaz.

## Kendi betiğinden haber

```powershell
.\Control-Wheel.exe --haber "Derleme bitti" "42 saniye"
```

İkinci yazı isteğe bağlıdır. Ada açık değilse hiçbir şey görünmez. Çıkış kodu: 0 iletildi, 1 ada açık değil, 2 yazı yok. Kodu okumak için programın bitmesi beklenmelidir:

```powershell
(Start-Process .\Control-Wheel.exe '--haber "Derleme bitti"' -Wait -PassThru).ExitCode
```

## İnternete giden bilgiler

- Hava durumu: yalnızca yazılan şehir ve konumu, `open-meteo.com`. Şehir yazılmadan istek gitmez.
- Şarkı sözleri: açılırsa çalan şarkının adı, sanatçısı ve süresi, `lrclib.net`. Başta kapalıdır.
- Duvar kağıtları: sayfası açılınca ya da "Her gün" seçilince `bing.com`, `picsum.photos` ve `wallhaven.cc`. Kişisel bilgi gitmez.
- Takvim: yalnızca eklenen .ics adresi.
- Yeni sürüm: günde bir kez `github.com` adresine son sürümün numarası sorulur. Program bu istekte kişisel bilgi yollamaz; her sitede olduğu gibi IP adresin görünür. Oyundayken sorulmaz, ayarlardan kapatılabilir.
- Web'de ara: aranan söz, tarayıcıda Google'a.
- İnternet testi: yalnızca basınca, modeme ve `1.1.1.1` adresine (yanıt yoksa `8.8.8.8`) kısa yoklamalar. İçinde bilgi yoktur.

Ekrandan alınan yazı Windows'un kendi yazı tanımasıyla bu bilgisayarda okunur, QR kod da burada üretilir; ikisi de internete gitmez.

Kopyalanan yazılar yalnızca bellekte durur. Kopyalanan resimler kayıt klasöründeki `pano` içine yazılır. İkisi de program kapanınca silinir, yalnızca sabitlenenler kalır. Parola yöneticilerinin gizli işaretlediği kopyalar alınmaz.

## Telefonla dosya ve yazı alışverişi

Telefon ve bilgisayar aynı ağda olmalıdır. Bağlantı "Telefon" denince açılır; "Kapat" denince, program kapanınca ya da 10 dakika kullanılmayınca kapanır. Adresinde her seferinde değişen, tahmin edilemeyen bir anahtar vardır; anahtarı bilmeyen hiçbir şey göremez. Telefon yalnızca raftaki dosyaları ve "Panodaki yazıyı gönder" ile yollanan yazıyı görür. Telefondan yazılan yazı panoya kopyalanır, bağlantıysa adadan açılabilir. Dosyalar ve yazılar internete çıkmaz ama ağ içinde şifresiz gider, bu yüzden kafe gibi yabancı ağlarda kullanılmamalıdır. İlk kullanımda Windows ağ izni sorar.

## Dosyalar

Kayıtlar `%LOCALAPPDATA%\Control Wheel` içinde: `serit.txt` favoriler, klasörler ve toplu açma listeleri, `ada.txt` ada ayarları ve raf, `gunler.txt` gün sayacı, `pano.txt` sabitlenen kopyalar, `uygulamalar.bin` program listesi.

`src` içinde: `ui.rs` pencere ve animasyon, `pen.rs` ve `draw.rs` çizim, `store.rs` kayıt, `helper.rs` ada açıkken çalışan yardımcı süreç, `watch.rs` ada kapalıyken haber veren küçük nöbetçi süreç. Diğer dosyaların her biri bir sayfanın ya da işin kendisidir ve ilk satırında ne olduğu yazar.

Ağır işler yalnızca gerektiğinde çalışan ayrı süreçlerdedir. Böylece sürekli duran süreç küçük kalır. Oyun tam ekrana geçince nöbetçi de kapanır. Oyun modu açıksa oyun boyunca yalnızca `hush.rs` süreci durur, o da uyur. Ekran kaydı (`film.rs`) ve telefon bağlantısı (`share.rs`) yalnızca kullanılırken vardır.

## Gereken Windows

Windows 10 (2004 ve sonrası) ya da Windows 11, 64 bit. Windows'un "N" sürümlerinde ekran kaydı ve video dönüştürme için Medya Özellik Paketi gerekir. Windows 10'da ekran kaydı sırasında Windows ekranın çevresine sarı bir çerçeve koyar, bunu kapatmaya izin vermez. Program şimdilik yalnızca Windows 11'de denendi.

## Derleme

```powershell
cargo test
cargo build --release
```

Rust 1.99 ile denendi. Çıktı `target\release\control-wheel.exe` yoluna yazılır. Derleme klasörü gibi yalnızca senin bilgisayarını ilgilendiren cargo ayarları `.cargo/yerel.toml` dosyasına yazılabilir, o dosya depoya girmez.

`--features dev` ile derlenen sürümde `--render <klasör>` sayfaları örnek verilerle resim olarak çizer. Bu sürüm, kurulu adayla karışmadan yanında çalışabilir.

## Lisans

[MIT](LICENSE). PixelPerch'ten ve Microsoft'un kitaplıklarından yararlanılan yerlerin lisansları [UCUNCU-TARAF.md](UCUNCU-TARAF.md) dosyasındadır.
