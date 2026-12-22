# SPEC: rustation-gui

## Tujuan
Aplikasi desktop `rustation-gui` (egui/eframe, ADR-005). Langkah 7a: pengaturan, beranda proyek, impor banyak penerbangan, pemrosesan berurutan yang bisa dilanjutkan, overlay progres, dan tampilan hasil. Langkah 7b: wizard trajektori, pengaturan kalibrasi, GCP, strip adjustment, dan batas sudut pindai. Penampil point cloud 3D (7c). Desain visual (`docs/design/gui.md`) dipasang: rel ikon, beranda, ruang kerja dengan penampil, dialog, dan kartu progres. Timeline jalur di bawah penampil membagi penerbangan menjadi jalur, belokan, dan transit, dan bisa menampilkan satu segmen saja. Dialog pewarnaan (7d) memilih sumber warna: tanpa warna, foto udara, atau ortomosaik. Langkah 8g: isi berkas kalibrasi tampil di Pengaturan. Langkah 8h: tab penerbangan lama di beranda. Langkah 8c: trajektori tampil di 3D begitu penerbangan dibuka, sebelum diproses. Langkah 8d: jalur bisa dipilih, rentang waktunya diubah, digolongkan ulang, dan hanya jalur terpilih yang diproses. Langkah 8f: dialog strip adjustment dan dialog hasilnya.

## API publik
Biner `rustation-gui` (tanpa argumen; build release memakai subsistem `windows`). Ia membutuhkan biner `rustation` di folder yang sama. Jendela mulai 1400 x 850, paling kecil 900 x 700.

Modul yang bergantung pada egui:
- `style`: semua warna, ukuran huruf, jarak, dan sudut desain sebagai konstanta; `apply(ctx)` (hanya tema gelap); `primary_button`, `process_button`, `danger_button`, `rail_button` (`Icon`, nama wajib untuk tooltip dan pembaca layar), `dialog_frame`, dan `card`.
- `viewer`: `Viewer` (`new(render_state)`, `load(ctx, path)`, `clear`, `set_max_points`, `set_flight(folder, track)`, `set_info(rows)`, `active`, `toggle`, `show_all`, `take_edit` (`Request`), `cloud_progress`, `points`, `ui(ui, lang)`, `has_timeline`, `timeline(ui, lang)`), `ColorMode`, `SegmentKind`, `DEFAULT_MAX_POINTS` (5 juta), `MAX_POINTS_LIMIT` (20 juta).

Pustaka (tidak bergantung pada egui):
- `text`: `Lang { Id, En }` (bawaan `Id`), `Text` dengan `get(lang)`, dan fungsi bertipe untuk teks bernilai (ADR-013). Tidak ada string UI di luar modul ini.
- `flights`: `Scan` (`start`, `poll`; membuang `Scan` membatalkan), `Entry`, `Stamp`, `sbg_date`, `membership`, `target_label`, `matches`, `checked_folders`, `MAX_DEPTH`, `MAX_VISITED`.
- `calib_view`: `Kind`, `read`, `used`, `Use`, `mask`, `mask_path`, `project_folder`, `InEffect`, `Page`, `File`, `Content`, `degrees`, `metres`. Tidak ada tipenya yang mengimplementasikan `Debug`.
- `settings`: `Settings { lang, rtklib, recent, data_folders }` dengan `default_path`, `load`, `save`, `remember`.
- `options`: `Field`, `Group`, `Values`, `relevant`, `canonical`, `check` (`Problem`, tanpa sistem berkas), `paths`, `check_path`, `parse_coordinate`, `override_yaml`, `default_paths`, `sbet_args`, `process_args`.
- `probe`: `spawn` (thread yang memeriksa jalur dan folder `_unfinished_`), `Found`, `Files`, `problems`, `flight_problems`, `shared_photos`; `recent` (satu thread per proyek terakhir), `Card`, dan `Summary`.
- `track`: `Track` (`from_trajectory`, `in_zone`, `between`, `polyline`, `length_between`, `position`, `bounds`), `TrackSegment`, `TrackError`, `load(folder)`, `Tracks` (`sync`, `get`, `track`, `edited`, `loading`, `retry`, `clear`), `seconds`.
- `open`: `command`, `path` (membuka berkas atau folder tanpa shell).
- `strip_report`: `value`, `has_result`, `summary` (`Summary`, `Change`, `Verdict`), `rows` (`Row`, `Item`), `copy_report`.
- `edits`: `run_lines` (`Blocked`), `stale`, `can_be_line`, `can_reset`, `can_revert`, `Edit`, `apply`, `set_range`, `set_skip`, `set_survey`, `revert`, `lines_rows`, `limits`, `Grip`, `drag`, `MIN_LINE_NS`.
- `project`: `Project` (`create`, `open`, `save`, `add_flight`, `effective`, `outdated`), `Flight` (`earlier_result`, `epsg`), `Project::result_file`, `summary`, `safe_name`, `path_key`, `default_location`, `dropped_folders`, `Own`, `State`, `Issue`, `AddError`, `check_flight`, `leftovers`, `CUT`, `OUTPUT`.
- `yaml`: `FileError` dan `Reason` (alasan milik aplikasi bertipe, supaya bisa diterjemahkan).
- `job`: `Job` (langkah perintah, folder sementara dan akhir), `command`, `cli_beside_exe`, `Batch` (antrean: `new`, `again`, `waiting`, `tick`, `cancel`, `cancelling`, `position`, `step`, `flight`, `progress`, `elapsed`, `is_finished`), `KEPT`, `NOT_DELETED`, `Spawner`, `Wake`.

## Layar
- **Rel ikon** (selalu tampil): Beranda (menutup proyek setelah menyimpannya; bila gagal disimpan, proyek tetap terbuka dan catatannya menawarkan "Tutup tanpa menyimpan", begitu juga saat jendela ditutup), Impor (langsung membuka dialog pilih folder, bisa beberapa sekaligus), Trajektori, Strip adjustment, Pewarnaan, dan di bawah Pengaturan. Tanpa proyek hanya Beranda dan Pengaturan yang aktif.
- **Beranda**: judul "Proyek" dengan jumlah proyek tersimpan, lalu di kanan kolom cari (nama atau folder), "Buka proyek" (langsung membuka dialog folder; folder tanpa berkas proyek menghasilkan catatan galat), dan "Proyek baru". Formulir proyek baru berisi nama, lokasi (bawaan `Documents/RUSTATION` di folder pengguna: `USERPROFILE` di Windows, `HOME` di OS lain; kosong bila tidak diketahui), dan folder hasilnya `<lokasi>/<nama aman>`. Nama aman: `<>:"/\|?*` dan karakter kendali menjadi `_`, spasi di awal serta titik dan spasi di akhir dibuang, nama cadangan Windows (`CON`, `NUL`, ...) diberi akhiran `_`. Nama proyek sendiri disimpan seperti diketik.
- **Kartu proyek** (280 x 132): ikon folder, nama (dipotong), jumlah penerbangan, waktu perubahan berkas proyek dalam UTC (diberi label UTC), dan folder (dipotong di tengah). Seluruh kartu satu widget berfokus: klik, Enter, atau Spasi membuka. Klik kanan atau tombol "..." menawarkan "Buka" dan "Hapus dari daftar" (folder tidak dihapus). Kartu dibaca di thread sendiri hanya dari berkas proyek dan waktu ubahnya. Proyek yang tidak bisa dibaca menampilkan alasannya dengan warna galat dan tetap bisa dihapus dari daftar. Tanpa proyek: ikon, "Belum ada proyek", petunjuk, dan tombol "Proyek baru".
- **Dialog berkas** (ADR-015): tombol "Pilih..." di samping setiap kolom jalur (folder keluaran, impor, lokasi proyek baru, RTKLIB, dan semua kolom jalur opsi), dengan nama aksesibel yang memuat nama kolom. Dialog dibuka dari `logic`, bukan saat menggambar, dimulai di folder yang sudah diketik (atau induknya) bila jalurnya lengkap, dan pembatalan tidak mengubah apa pun. Hasilnya disimpan dan diperiksa seperti isian yang ditinggalkan. Kolom teks tetap ada.
- **Seret-lepas**: berkas `.sbg`, `.hesai`, atau `.ys` berarti folder yang memuatnya; folder yang sama dihitung sekali. Tanpa proyek terbuka, folder proyek dibuka; folder lain mengisi formulir proyek baru sehingga hasilnya folder itu; akar drive atau nama yang akan diubah `safe_name` hanya membuka formulirnya.
- **Ruang kerja**: panel proyek (nama, folder keluaran, pohon penerbangan, bagian "Keluaran" dan "Tempel jalur folder" yang tertutup, catatan sisa `_unfinished_`) yang bisa digulir dengan "Proses semua" tetap di bawah; penampil 3D di kanan, timeline di bawah penampil (tinggi awal 150, bisa diubah sampai setengah ruang kerja; hanya bila ada trajektori atau cloud punya segmen); bilah status di dasar jendela.
- **Pohon proyek**: baris penerbangan (tebal bila terpilih; folder di tooltip) dengan status dan menu "..." ("Buka folder hasil" bila ada hasil, lewat `explorer`/`open`/`xdg-open`; "Hapus dari daftar" dengan konfirmasi). Di bawah penerbangan terpilih: jalur survei J01.. dengan durasi dan grup tertutup "Transit (n)" berisi T01.. (belokan dan transit); klik mengisolasi, klik lagi atau Escape menampilkan semua. Penerbangan terakhir dipilih, atau yang pertama, selalu terpilih.
- **Bilah status**: di kiri kegiatan (memproses n dari m dengan persen, memuat trajektori, memuat cloud dengan persen, judul pesan terakhir, atau "Siap"); di kanan EPSG dan titik tampil / total penerbangan terpilih.
- **Hasil di penampil**: memilih penerbangan memuat `<made_in, atau output>/<folder dari baris report "output: ">/<name>.laz`. Berkas dimuat saat pilihan atau jalur itu berubah dan saat proses penerbangan terpilih berakhir, tidak setiap frame; mengeklik penerbangan lagi mengulang pemuatan yang gagal. Nama folder dari laporan yang memuat pemisah jalur atau diawali `_unfinished_` diabaikan. Berkas yang sudah tidak ada disebut di area penampil.
- **Dialog** (modal, daftar halaman di kiri, isi digulir, "Tutup" selalu tampak): Trajektori (Sumber, Base, Ringkasan), Strip adjustment dan hasilnya (lihat di bawah; tanpa daftar halaman), Pewarnaan (Sumber warna), Pengaturan (Umum, Kalibrasi, LiDAR, Kamera; tanpa proyek Umum, LiDAR, Kamera). Halaman trajektori, pewarnaan, dan kalibrasi memilih "Seluruh proyek" atau satu penerbangan. Tanpa proyek hanya Pengaturan (Umum, LiDAR, Kamera). Escape atau "Tutup" menutup; proyek dan pengaturan disimpan saat itu, juga bila kursor masih di kolom. Fokus masuk ke daftar halaman saat dibuka dan kembali ke tombol asal saat ditutup.
- **Kartu progres**: di tengah, latar diredupkan dan dikunci dari mouse dan keyboard; fokus di "Batalkan" (atau "Lanjutkan pemrosesan" pada konfirmasi tutup).
- **Pesan** (galat, pengaturan belum lengkap): di atas layar yang terbuka, atau di dalam dialog dan kartu progres, dengan judul berupa kata dan tombol tutup.

## Penerbangan lama
- Beranda punya dua tab di bawah judul: "Proyek" dan "Penerbangan lama" (peran aksesibel tab, dengan status terpilih). Kolom cari di judul melayani keduanya; di tab kedua ia menyaring menurut nama, jalur, atau nama proyek.
- Folder data disimpan di `data_folders`. "Tambah folder data" memakai dialog folder; tiap folder bisa dihapus dari daftar (tidak ada yang disentuh di disk); "Pindai ulang" memindai lagi.
- Pemindaian berjalan di thread sendiri dan hasilnya muncul bertahap. Penerbangan adalah folder yang lolos `check_flight`. Folder data diperiksa sampai 3 tingkat di bawahnya, melebar lebih dulu; folder penerbangan tidak dimasuki; symlink dan junction tidak diikuti; folder yang tidak bisa dibaca dilewati. Paling banyak 5000 folder per pemindaian; bila tercapai, layar mengatakannya. Meninggalkan tab, membuka proyek, atau memindai ulang membuang pemindaian lama (dibatalkan secara kooperatif).
- Baris, terbaru dulu (tanpa tanggal di akhir): kotak centang, nama folder (jalur lengkap di tooltip), waktu UTC, ukuran `.sbg` + `.hesai` + `.ys`, ada tidaknya `.sbet`/`sbet_*.out` dan `.las`/`.laz` di folder itu, dan proyek terakhir yang sudah memuatnya. Waktu diambil dari log UTC pertama di `.sbg` yang layak menjadi acuan jam, dalam 8 MiB pertama; bila tidak ada, "-". Koordinat dan nama tempat tidak ditampilkan. Hanya baris yang terlihat yang digambar.
- "Tambah ke proyek": pilih proyek terakhir yang terbaca, atau proyek baru (formulir yang sudah ada; penerbangan diimpor setelah proyek dibuat). Memakai jalur impor biasa, lalu proyek terbuka. Untuk proyek baru, centang masih bisa diubah sampai "Buat proyek" ditekan, dan jumlah di formulir mengikutinya. Proyek terakhir yang namanya sama dibedakan dengan foldernya di menu.
- Thread pemindai yang berhenti mendadak tetap mengakhiri keadaan "Memindai".

## Isi kalibrasi
- Halaman LiDAR dan Kamera di Pengaturan menampilkan, hanya untuk dilihat, berkas `.profile` atau `.camera` di folder yang berlaku: folder yang diketik (proyek, atau penerbangan yang punya pengaturan sendiri), atau folder bawaan penerbangan. Penerbangannya adalah yang dipilih di "Pengaturan untuk", atau yang dipilih di ruang kerja; tanpa keduanya, pengaturan proyek dengan folder bawaan penerbangan pertama. "Pilih..." melihat folder lain dan tidak disimpan. Di atasnya tetap ada kolom nilai ketikan, bila dipilih.
- Pernyataan tentang pemrosesan hanya untuk folder yang berlaku, tidak untuk folder yang dipilih lewat "Pilih..." (di sana hanya disebut tidak ada atau ada beberapa berkas). Bila sumber warna bukan foto udara, halaman Kamera mengatakan kalibrasi kamera tidak dipakai, tanpa pernyataan dipakai atau ditolak; folder yang tampil tetap folder kamera yang diketik, atau bawaan penerbangan. "Muat ulang" membaca folder lagi. Di jalur folder yang tampil, bagian di antara tiga bagian terakhir yang memuat deret 5 angka atau lebih disamarkan seperti nama berkas. Berkas ditandai "dipakai pemrosesan" bila ia satu-satunya (aturan `find_one` di CLI); lebih dari satu disebut ambigu; berkas kamera yang tidak memuat tepat satu kamera disebut akan ditolak. Bila penimpaan kalibrasi aktif, halaman mengatakannya.
- LiDAR: set yang dipakai, boresight dan lever arm global, dan tabel 32 beam. Kamera: ukuran citra, pemasangan, intrinsik, dan time offset. Nama, pemindai, dan tanggal tidak diekspos parser, jadi hanya nama berkas yang tampil, dengan setiap deret angka disamarkan kecuali 2 terakhir.
- Berkas dibaca dan diurai di thread latar (paling banyak 50 per folder, 1 MiB per berkas). Nilai hanya tampil di layar: tidak masuk log, pesan galat, pengaturan, atau berkas proyek. Galat hanya memuat jalur kunci atau alasan I/O, tanpa nama berkas.

## Trajektori
- Satu thread per penerbangan proyek terbuka, paling banyak 2 sekaligus. Membaca satu-satunya `.sbg` di akar folder dengan `rustation_geo::trajectory_from_sbg`, memilih zona UTM seperti `rustation process` tanpa `--zone` (dari pose di tengah rentang; bila di sana ada celah, dari sampel terdekat), dan memotongnya dengan `flight_segments`. Membuang proyek atau penerbangan menghentikan pembacaannya.
- Disimpan: polyline `f64` (easting, northing, tinggi elipsoid) berjarak 0,2 detik ditambah semua batas segmen, segmen dengan jenis, batas `GpsTime` persis dan panjang, dan EPSG. Jalur survei bernomor J01.., belokan dan transit T01.., menurut waktu. Galat tampil di penerbangannya; mengeklik penerbangan itu mencoba lagi.
- Hasil yang dibuat dengan trajektori sendiri (PPK) dapat bergeser dari garis EKF ini. Bila laporan hasil menyebut zona UTM lain (penerbangan di batas zona), garis diproyeksikan ulang ke zona laporan; kartu info dan bilah status menampilkan CRS laporan.

## Jalur yang diproses
- Suntingan disimpan per penerbangan sebagai `edits` di berkas proyek. Tiap entri memuat `at` (ns GPS di tengah segmen otomatis) dan bila perlu `kind` (`survey`/`transit`), `start`, `end` (ns GPS), `skip`. Entri dicari dengan waktu, bukan nomor; entri di luar semua segmen diabaikan. Tidak ada posisi.
- `edits::apply` memberi satu segmen tampil per segmen otomatis, pada indeks yang sama. Jalur survei diproses lebih dulu menurut waktu dan tidak pernah bertumpuk (jalur berikut mulai paling cepat 1 ns setelahnya); belokan dan transit mengisi sela di antaranya, terpotong atau memanjang (hanya tampilan). Segmen tanpa durasi tidak bernomor dan tidak tampil. Jalur dinomori J01.., lainnya T01.., menurut waktu.
- Pohon: kotak centang per jalur, "Semua", "Tidak ada", "n dari m jalur dipilih"; menu klik kanan atau tombol "..." untuk "Jadikan transit", "Jadikan jalur survei", "Kembali ke otomatis". Jalur yang rentang atau jenisnya diubah diberi tanda "diubah".
- Pemrosesan: bila trajektori termuat, `Job` menulis `<name>_lines.txt` di folder proses (baris `<start> <end>`, detik GPS dengan 9 desimal dari ns bulat) berisi jalur tercentang dan memberi `--lines`. Hanya titik di dalam jalur itu yang ditulis. Penerbangan tanpa jalur tercentang, atau yang punya suntingan tetapi trajektorinya gagal dimuat, tidak diproses dan disebut beserta alasannya; yang lain tetap jalan (`Batch::without`). Penerbangan tanpa jalur otomatis dan tanpa suntingan jalan tanpa `--lines`. Selama trajektori masih dibaca, "Proses semua" dan "Proses lagi" nonaktif dengan alasan. Trajektori gagal tanpa suntingan: tanpa `--lines` (pipeline mendeteksi sendiri), dan panel mengatakannya; dengan suntingan: panel menawarkan "Hapus suntingan jalur".
- Baris yang dipakai disimpan sebagai `used_lines`. Bila berbeda dari pilihan sekarang, hasil ditandai usang dengan catatan bahwa nomor J di cloud bisa berbeda. Hasil tanpa catatan ini dianggap dibuat dari jalur otomatis: usang bila jalur sekarang berbeda dari itu.
- Tidak ada aksi pada satu segmen yang boleh memotong atau menghilangkan jalur lain: "Jadikan jalur survei" memakai rentang yang sedang tampil, dan reset serta "Kembali ke otomatis" dipotong ke ruang di antara jalur tetangga (nonaktif bila kurang dari 1 detik).

## Penampil 3D
- Garis trajektori digambar dengan painter egui di atas cloud, diproyeksikan `f64` di CPU dan dipotong di bidang dekat. Jalur survei abu-abu, belokan dan transit lebih redup, yang disorot putih, yang aktif bergradasi dari awal ke akhir dan lebih tebal. Sorot dalam 8 px menampilkan "J05 · 92.0 s · 1.24 km"; klik (bukan seret) mengisolasi.
- Grid tanah pada persentil 1 tinggi cloud (tanpa cloud: titik trajektori terendah), jarak 1/2/5 x 10^n m menurut zoom, paling banyak sekitar 50 garis per arah, digambar sebelum cloud; bisa dimatikan.
- Kamera dipaskan ke cloud, atau ke trajektori bila belum ada cloud. Cloud yang datang sesudah pengguna menggerakkan kamera tidak mengubah pandangan.
- Kartu mengambang: bilah tampilan di atas tengah (tampak atas, perspektif, paskan, grid; warna dan ukuran titik sebagai combo), info penerbangan di kanan atas (bisa diciutkan, diingat selama sesi; tertutup bila tampilan lebih sempit dari 600 px), segmen aktif di kiri bawah, legenda warna di kanan bawah. Kartu info hanya memuat nilai dari trajektori dan baris laporan: tidak pernah koordinat, nilai kalibrasi, atau nomor seri.
- Jendela harus memakai renderer wgpu dengan `NativeOptions::depth_buffer = 32`.
- Berkas dibaca lewat `rustation_lasio::read_cloud` di thread latar; buffer GPU (paling banyak 2 juta titik per buffer, 24 byte per titik) juga dibuat di thread itu. Muatan baru, `clear`, atau membuang `Viewer` membatalkan yang sedang berjalan. Pipeline dibuat sekali; muatan baru hanya mengganti buffer, dan buffer lama dibuang saat muatan dimulai. Thread yang panic tetap membangunkan UI, yang menampilkan pesan bahwa pemuatan berhenti.
- Mode warna diganti lewat uniform tanpa mengunggah ulang: tinggi (viridis, CC0), intensitas (abu-abu), jalur terbang dan nomor return (Okabe-Ito, abu-abu menggantikan hitam, berulang tiap 8), RGB (hanya bila berkas berwarna; bawaan bila ada, selain itu tinggi). Rentang tinggi dan intensitas memakai persentil 1 sampai 99 dari titik yang dimuat. Bila kanal warna terbesar dari titik yang dimuat paling besar 255, berkas dianggap menyimpan warna 8 bit dan byte bawah yang dipakai; selain itu byte atas. Legenda dibatasi pada ruang di bawah bilah tampilan dan bisa digulir.
- Ukuran titik: Otomatis (bawaan; piksel per meter di target kamera kali jarak rata-rata titik, dibatasi 1 sampai 6 px logis), 1 piksel fisik, atau quad 2 piksel logis.
- Navigasi: seret kiri memutar, seret kanan atau tengah menggeser, roda memperbesar; tombol tampak atas (utara di atas, timur di kanan), perspektif, dan paskan. Bila penampil berfokus: panah memutar, Shift+panah menggeser, `+`/`-` memperbesar. Klik ganda untuk memilih pusat putar belum ada.
- Koordinat kamera `f64` relatif terhadap origin cloud sampai matriks akhir.
- Vertex (24 byte): posisi, `attr`, warna, dan waktu (`f32` detik sejak `Cloud::time_origin`); 5 juta titik memakai 120 MB, 20 juta 480 MB. `attr`: bit 0..16 intensitas, 16..24 indeks segmen, 24..28 nomor return, 28..31 slot warna. Isolasi tanpa trajektori memakai masker segmen cloud; dengan trajektori memakai jendela waktu segmen (termasuk rentang yang diubah), inklusif dan dilebarkan satu langkah `f32` di tiap sisi. Ketelitian `f32` di batas: sekitar 0,12 ms pada setengah jam, 0,5 ms pada dua jam. Titik di luar dipindah ke luar volume klip, tanpa mengunggah ulang. Cloud tanpa waktu GPS tidak disaring.
- Warna mode "jalur terbang" mengikuti nomor J trajektori (dipetakan menurut tumpang waktu), juga bila ada jalur yang dilewati; legenda menampilkan J... Tanpa trajektori: nomor jalur cloud.
- Kemajuan muat cloud tampil sebagai kartu di bawah bilah tampilan bila trajektori tampil.

## Strip adjustment
- Dialog (560 px, isi digulir) untuk penerbangan terpilih: nama, kartu koreksi (bila `adjust` dipilih atau hasil terakhir memuatnya; "Hapus koreksi" hanya menghapus pilihan `adjust`, tidak ada berkas yang disentuh, tidak pernah menampilkan nilai), kotak centang jalur yang sama dengan pohon (`skip`), GCP opsional (jumlah titik dibaca di thread; galat dalam kata), sudut pindai. `adjust`, GCP, dan sudut pindai berlaku untuk seluruh proyek.
- Kotak "Pakai strip adjustment" di atas menampilkan pilihan; "Simpan" menyimpan yang tampil, "Jalankan" menyalakannya dan memproses penerbangan itu lewat antrean biasa; "Hapus koreksi" hanya menghilangkan centang. Jumlah GCP dibaca saat dialog dibuka, kotak dicentang, berkas dipilih, atau kolom ditinggalkan. Kotak centang jalur tersusun 1 sampai 4 kolom, diisi kolom demi kolom. Bila `adjust` berlaku dan jalur tercentang kurang dari 2, penerbangan itu tidak diproses. Dialog hasil dan kartu "koreksi tersimpan" hanya untuk hasil yang sudah terbit. Laporan disalin ke nama sementara lalu diganti nama. "Jalankan" nonaktif dengan alasan: proses berjalan, trajektori atau pemeriksaan berkas belum selesai, kurang dari 2 jalur, atau GCP dicentang tetapi belum terbaca.
- Dialog hasil (820 x 720) dibuka dari tombol di panel, hanya bila laporan memuat `adjust: solved`; tidak muncul sendiri. Kartu angka rerata |dz|, RMSE antar jalur, dan RMSE GCP, sebelum dan sesudah, dengan persen dan kata; tabel pasangan, simpangan baku, per jalur, dan hitungan adjustment. Nilai yang tidak ada ditulis "tidak ada". Tanpa nilai koreksi, posisi, atau nama GCP; dz per GCP hanya ada di laporan HTML. "Buka laporan" (`<name>_report.html`, program bawaan sistem), "Simpan laporan" (dialog simpan sistem, disalin di thread), "Buka folder hasil". Hasil usang disebut di atas.
- Gagang timeline: Escape saat menyeret membatalkan dan mengembalikan rentang sebelumnya. Sumbu timeline selalu seluruh penerbangan; bagian yang tidak tercakup segmen digambar redup di timeline dan di 3D.

## Timeline
- Bila trajektori sudah termuat, timeline menampilkan segmennya (seluruh penerbangan, J.. dan T..), tanpa menunggu cloud. Penanda waktu (garis dengan gagang di sumbu): klik atau seret, panah 1 detik, Shift+panah 10 detik; tooltip memuat jam:menit:detik sejak awal dan waktu GPS harian. Posisinya tampil di 3D sebagai titik merah dengan tongkat ke grid.
- Bila jalur survei aktif, bilah memperbesar ke jalur itu dengan tepi 25% durasinya (paling sedikit 5 detik); "Tampilkan semua" kembali. Judul memuat nama, waktu GPS harian awal dan akhir, tanda "diubah", dan "Reset jalur". Di atas bilah ada garis dimensi "J05 · 92.0 s". Gagang awal dan akhir bisa diseret, badan jalur menggeser seluruh rentang dengan durasi tetap. Tempel dalam 8 px ke batas segmen otomatis (tepi rentang saat ini tidak menarik). Minimal 1 detik, tidak melewati penerbangan atau jalur lain. Gagang bisa difokus: panah 0,1 detik, Shift 1 detik. Perubahan tampil langsung dan disimpan saat dilepas. Penanda waktu tetap berlaku.
- Tanpa trajektori (mis. `.sbg` sudah tidak ada) berlaku aturan dari cloud berikut.
- Segmen dihitung saat memuat, dari titik yang dimuat (setelah penipisan). Tiap `point_source_id` bukan nol menjadi satu jalur. Titik bernomor 0 dibagi menurut celah di antara waktu mulai jalur: sebelum jalur pertama dan sesudah jalur terakhir adalah transit, di antaranya belokan (tanpa jalur: satu transit). Blok survei yang tidak dikenali `geo::survey_lines` (mis. blok kedua berarah lain) ikut terhitung sebagai transit atau belokan. Urutan menurut waktu mulai.
- Tanpa waktu GPS (semua titik berwaktu sama) atau bila segmen lebih dari 255, tidak ada timeline.
- Panel: judul, jumlah jalur/belokan/transit, "Tampilkan semua" (aktif hanya saat satu segmen diisolasi), bilah waktu, sumbu menit:detik sejak titik pertama, dan baris yang menyebut segmen yang ditampilkan. Jalur memakai warna mode jalur terbang dan bernomor bila muat; belokan dan transit abu-abu dan lebih pendek. Tiap segmen paling sempit 8 px (lebih sempit bila tidak muat), sehingga posisi segmen yang sangat pendek bisa bergeser beberapa piksel dari waktunya. Jalur yang waktunya bertumpuk (berkas gabungan) digambar sampai awal segmen berikutnya.
- Klik mengisolasi segmen, klik lagi menampilkan semua. Tiap segmen adalah satu widget berfokus: Tab atau panah berpindah, Enter atau Spasi mengaktifkan, Escape menampilkan semua. Nama untuk pembaca layar memuat jenis, nomor jalur, waktu mulai, durasi, jumlah titik, dan status terpilih.
- Pilihan direset saat cloud dimuat atau dibuang.
- Contoh: `cargo run -p rustation-gui --example viewer -- [berkas.las|.laz]`; tanpa argumen membuat cloud sintetis di folder sementara.

## Berkas
Pengaturan: `%APPDATA%\RUSTATION\settings.yaml`; di OS lain `$XDG_CONFIG_HOME/RUSTATION/settings.yaml` atau `~/.config/RUSTATION/settings.yaml`. Kunci: `language` (`id`/`en`), `rtklib` (folder, boleh kosong; diteruskan sebagai `RUSTATION_RTKLIB`), `recent` (paling banyak 10 folder proyek), `data_folders` (folder data penerbangan lama; boleh tidak ada). Berkas rusak: galat, bawaan dipakai, salinan disimpan sebagai `settings.bad`.

Proyek: folder berisi `rustation-project.yaml`:

```yaml
version: 2
name: <nama proyek>
selected: <nama penerbangan terakhir dilihat; boleh tidak ada>
output: <folder keluaran, jalur lengkap; bawaan <proyek>/output>
options: {<kunci opsi>: <teks seperti diketik>}
flights:
  - name: <unik di proyek; nama folder dan berkas keluaran>
    folder: <jalur lengkap>
    state: not_started | running | done | failed | cancelled | interrupted
    report: [<baris "kunci: nilai" dari pipeline>]
    error: [<baris galat terakhir>]
    trajectory: {...}   # hanya bila penerbangan pernah punya pengaturan trajektori sendiri
    trajectory_on: false  # hanya bila dimatikan; nilainya tetap disimpan
    calib: {...}        # sama, untuk kalibrasi (calib_on)
    color: {...}        # sama, untuk pewarnaan (color_on)
    used: {...}         # opsi yang dipakai hasil terakhir yang selesai
    made_in: <folder keluaran hasil itu; tidak ada berarti output proyek>
```

(Aplikasi menulisnya dalam gaya flow YAML dengan semua teks berkutip ganda.) Berkas versi 1 (7a) tetap dibaca; yang ditulis selalu versi 2. Pengaturan pewarnaan memperluas versi 2 (versi itu belum dirilis); berkas tanpa kunci pewarnaan berarti tanpa warna, sehingga hasil lamanya tetap berlaku. Kunci opsi adalah `Field::key`; kunci tak dikenal adalah galat. Kunci yang tidak ada berarti bawaan; tanpa `*_on`, pengaturan penerbangan itu berlaku. Berkas proyek memuat koordinat base dan nilai kalibrasi yang diketik: perlakukan seperti data penerbangan.

Berkas dibaca secara defensif: maksimal 4 MiB, kedalaman 8, tanpa alias, satu dokumen; `name` tidak boleh memuat pemisah jalur atau diawali `_unfinished_` (tidak peka huruf besar). Masukan salah menghasilkan galat bertipe yang menyebut berkas, tidak pernah panic. Sebelum menulis, teks hasil diurai ulang dan dibandingkan dengan nilainya (juga batas 4 MiB); bila tidak sama, galat dan berkas lama tidak disentuh. Penulisan lewat berkas sementara, `sync_all`, lalu rename.

`report` paling banyak 2000 baris per proses; bagian tengah dipotong dan diganti baris `report_cut` (ditampilkan sebagai keterangan), supaya angka GCP dan strip di akhir tetap ada. Bila berkas proyek akan melewati 4 MiB, `save` memotong `report` dan `error` semua penerbangan dengan cara yang sama sampai muat.

"Proses lagi" tidak menghapus laporan sebelumnya: laporan dan nama folder hasil lama diganti hanya setelah hasil baru terbit. Proses ulang yang gagal atau dibatalkan menampilkan galatnya dan hasil lama, dengan keterangan bahwa itu dari proses sebelumnya.

## Pengaturan pemrosesan
- **Trajektori** (proyek, bisa diganti per penerbangan): EKF dari `.sbg` (bawaan) atau trajektori sendiri (`rustation sbet`, lalu `process --trajectory`). Koordinat base: derajat desimal atau derajat-menit-detik dengan N/S/E/W atau U/S/T/B; nilai yang terbaca ditampilkan di bawah kolom. Tinggi elipsoid atau ortometrik (N diketik atau dari `.sbg`), tinggi antena (header RINEX atau diketik), berkas obs base (otomatis atau dipilih), SNR mask.
- **Kalibrasi** (proyek, bisa diganti per penerbangan): dari penerbangan (bawaan) atau `--calib`; penimpaan dari berkas YAML (`--overrides`) atau nilai yang diketik, yang ditulis sebagai `<name>_overrides.yaml` di folder hasil. Nilai LiDAR yang diketik memilih set `mounting-parameters` (satu pemasangan untuk semua beam), jadi keenam nilai (boresight dan lever arm) wajib diisi bersama. Nilai kamera yang diketik hanya berlaku (dan ikut `canonical`) bila sumber warna adalah foto udara; nilai kamera yang ditolak `check` tetap ikut, sehingga proses ditolak. Pipeline hanya menerima satu kamera: nomor kamera tidak ditanyakan, penimpaan ketikan selalu memakai kamera 0, dan kunci `camera_index` hanya dibaca agar proyek lama bisa dibuka. `f` harus > 0 dan `a` > -0.5 (aturan `CameraModel`). `time-offset` kamera tidak ditawarkan karena tidak dipakai pipeline; waktu foto diatur dengan latensi foto.
- **Pewarnaan** (proyek, bisa diganti per penerbangan): tanpa warna (bawaan, baris perintah sama seperti sebelumnya), foto udara (`--color`, dengan `--photos`, `--camera-calib`, `--photo-latency` bila diisi; latensi dalam -5 sampai 5 detik; 0.25, bawaan pipeline, sama dengan kosong), atau ortomosaik (`--ortho`, berkas `.tif`/`.tiff`). Kolom yang tidak berlaku untuk sumber terpilih tidak ditampilkan dan tidak ikut `canonical`. Folder kalibrasi kamera harus berisi tepat satu `*.camera`. Bila kolom folder dikosongkan, `<penerbangan>/EmbeddedCameraPhotos` dan `<penerbangan>/calibration/Camera` diperiksa di thread pemeriksa; "Proses" menolak penerbangan yang tidak memilikinya. Folder foto (diketik atau bawaan) harus memuat paling sedikit satu berkas `*.jpg` langsung di dalamnya. Foto milik satu penerbangan: "Proses" menolak folder foto ketikan yang sama dengan milik penerbangan lain di proyek (teksnya dibandingkan sebagai jalur; di Windows tanpa peka huruf besar). Kelengkapan foto dan isi GeoTIFF (zona, cakupan) baru diperiksa oleh pipeline.
- **Pemrosesan** (proyek): `--gcp`, `--adjust`, `--scan-angle`.
- `process` selalu diberi `--progress`.
- Berkas GCP dibaca dengan `rustation_geo::read_gcp` (baris pertama `ID X Y Z`, paling besar 1 MiB) sebelum proses dimulai; pesannya hanya menyebut nomor baris.
- Menggambar layar tidak menyentuh sistem berkas. Jalur di pengaturan dan folder `_unfinished_` diperiksa di thread sendiri saat kolom ditinggalkan, proyek dibuka, antrean selesai, dan "Proses" ditekan (proses dimulai setelah pemeriksaan kembali).
- Isian divalidasi di bawah kolomnya; "Proses" menolak pengaturan yang belum lengkap. Galat dan hasil tidak memuat koordinat base atau nilai kalibrasi.
- Bila pengaturan yang berpengaruh berubah, penerbangan selesai menawarkan "Proses lagi"; hasil lama tetap ada. Isi berkas GCP atau penimpaan yang berubah di luar aplikasi tidak terdeteksi.
- Tiap halaman pengaturan adalah satu fungsi di `gui/src/view/` dengan keadaan di `Form`; `view/dialog.rs` menyusunnya menjadi dialog.

## Invariant
- Logika aplikasi tidak bergantung pada egui.
- Pipeline dijalankan sebagai proses anak `rustation` (ADR-005). `gui` tidak menyalin logika pipeline dan tidak memanggil crate inti untuk memproses. Di Windows anak tidak membuka jendela konsol.
- Satu anak pada satu waktu. `running` yang ditemukan saat proyek dibuka menjadi `interrupted`. "Proses semua" melewati yang `done` dan penerbangan yang foldernya tidak memuat tepat satu `.sbg`, `.hesai`, dan `.ys` di akar.
- Semua langkah menulis ke folder `<output>/_unfinished_<name>_<pid>-<n>/` dengan nama berkas akhir (`<name>.laz`, `.sbet`, `_smrmsg.out`, `_ppk/`, `_adjust.txt`, ...). Folder itu dibuat dengan `create_dir` (bentrok adalah galat), lalu di-rename menjadi `<output>/<name>/` (atau `<name>_<k>`) hanya setelah semua langkah sukses. Hasil yang sudah ada tidak pernah ditimpa.
- Aplikasi hanya menghapus folder yang dibuat proses itu sendiri, saat gagal atau batal. Folder `_unfinished_` sisa proses lain ditampilkan di layar proyek dan tidak pernah dihapus.
- Penghapusan folder itu berjalan di luar thread UI, dicoba ulang sekitar 2 detik; bila tetap gagal, hasil penerbangan menyebut folder yang harus dihapus sendiri (ia bisa memuat posisi base).
- Bila rename gagal, folder hasil yang lengkap dipertahankan dan jalurnya disebut di hasil penerbangan.
- Batal, menutup jendela (setelah konfirmasi), atau membuang `Batch` membunuh anak beserta seluruh turunannya (Windows: `taskkill /T /F`; Unix: process group) dan menunggunya. Kegagalan `taskkill`/`kill` diulang sekali. Bila GUI sendiri dimatikan paksa, anak tidak ikut dibunuh; hasilnya tetap bernama `_unfinished_`.
- stdout dan stderr anak dibaca terus-menerus. Baris stderr `progress: <0..100>` menjadi persentase; tanpa baris itu progres tak tentu. UI thread tidak menunggu anak.
- Menutup jendela menyimpan isian yang masih terbuka. Menghapus penerbangan dari daftar meminta konfirmasi; labelnya memuat nama penerbangan.
- Galat pipeline dan sistem berkas tetap bahasa Inggris, di bawah judul terjemahan.
- Status ditampilkan dengan kata, bukan warna saja; semua kontrol bisa dicapai keyboard; kolom teks berlabel. Pembaca layar (NVDA/Narrator) diuji sebelum v0.1.

## Batas yang diketahui
- Lokasi bawaan proyek baru selalu `Documents/RUSTATION` di folder pengguna, juga bila folder Documents Windows dialihkan (mis. ke OneDrive); jalur lengkapnya tampil di formulir.
- Selama dialog berkas terbuka jendela tidak digambar ulang (ADR-015). Waktu di kartu dalam UTC, bukan waktu lokal (waktu lokal butuh dependensi baru).
- Bila anak berakhir sendiri sementara cucunya masih hidup, antrean menunggu cucu itu menutup pipa (CLI membatasi tiap alat RTKLIB 10 menit).
- Bila `taskkill`/`kill` tetap gagal, hanya anak langsung yang dibunuh: cucunya bisa terus hidup, antrean menunggunya, dan folder prosesnya mungkin tidak bisa dihapus.
- Membuka proyek, memeriksa folder penerbangan, menyimpan, serta membuat folder keluaran masih berjalan di thread UI; jalur jaringan yang mati bisa membekukan jendela di situ.
- Penutupan paksa saat penghapusan folder berlangsung meninggalkan folder `_unfinished_`.
- Dua jendela pada proyek yang sama tidak dicegah.

## Non-goals
- LOD, octree, picking, pengukuran, dan penanganan perangkat GPU hilang.
- Kalibrasi per beam yang diketik (hanya lewat berkas).

## Rujukan
ADR-005, ADR-013; `docs/research/spike-gui.md`
