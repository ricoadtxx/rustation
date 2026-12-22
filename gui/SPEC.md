# SPEC: rustation-gui

## Tujuan
Aplikasi desktop `rustation-gui` (egui/eframe, ADR-005). Langkah 7a: pengaturan, beranda proyek, impor banyak penerbangan, pemrosesan berurutan yang bisa dilanjutkan, overlay progres, dan tampilan hasil. Langkah 7b: wizard trajektori, pengaturan kalibrasi, GCP, strip adjustment, dan batas sudut pindai. Penampil point cloud 3D (7c). Desain visual (`docs/design/gui.md`) dipasang: rel ikon, beranda, ruang kerja dengan penampil, dialog, dan kartu progres. Timeline jalur di bawah penampil membagi penerbangan menjadi jalur, belokan, dan transit, dan bisa menampilkan satu segmen saja. Dialog pewarnaan (7d) memilih sumber warna: tanpa warna, foto udara, atau ortomosaik. Langkah 8g: isi berkas kalibrasi tampil di Pengaturan. Langkah 8h: tab penerbangan lama di beranda. Langkah 8e: wizard trajektori empat halaman (termasuk muat SBET dan pemeriksaan base station), laporan trajektori, dan ekspor LAS/LAZ.

## API publik
Biner `rustation-gui` (tanpa argumen; build release memakai subsistem `windows`). Ia membutuhkan biner `rustation` di folder yang sama. Jendela mulai 1400 x 850, paling kecil 900 x 700.

Modul yang bergantung pada egui:
- `style`: semua warna, ukuran huruf, jarak, dan sudut desain sebagai konstanta; `apply(ctx)` (hanya tema gelap); `primary_button`, `process_button`, `danger_button`, `rail_button` (`Icon`, nama wajib untuk tooltip dan pembaca layar), `dialog_frame`, dan `card`.
- `viewer`: `Viewer` (`new(render_state)`, `load(ctx, path)`, `clear`, `set_max_points`, `ui(ui, lang)`, `has_timeline`, `timeline(ui, lang)`), `ColorMode`, `SegmentKind`, `DEFAULT_MAX_POINTS` (5 juta), `MAX_POINTS_LIMIT` (20 juta).

Pustaka (tidak bergantung pada egui):
- `text`: `Lang { Id, En }` (bawaan `Id`), `Text` dengan `get(lang)`, dan fungsi bertipe untuk teks bernilai (ADR-013). Tidak ada string UI di luar modul ini.
- `flights`: `Scan` (`start`, `poll`; membuang `Scan` membatalkan), `Entry`, `Stamp`, `sbg_date`, `projects_of`, `matches`, `checked_folders`, `MAX_DEPTH`, `MAX_VISITED`.
- `calib_view`: `Kind`, `read`, `used`, `Use`, `mask`, `project_folder`, `Page`, `File`, `Content`, `degrees`, `metres`. Tidak ada tipenya yang mengimplementasikan `Debug`.
- `settings`: `Settings { lang, rtklib, recent, data_folders }` dengan `default_path`, `load`, `save`, `remember`.
- `options`: `Field`, `Group`, `Values`, `relevant`, `canonical`, `check` (`Problem`, tanpa sistem berkas), `paths`, `check_path`, `parse_coordinate`, `override_yaml`, `default_paths`, `sbet_args`, `process_args`.
- `probe`: `spawn` (thread yang memeriksa jalur dan folder `_unfinished_`), `Found`, `Files`, `problems`, `flight_problems`, `shared_photos`; `recent` (satu thread per proyek terakhir), `Card`, dan `Summary`.
- `project`: `Project` (`create`, `open`, `save`, `add_flight`, `effective`, `outdated`), `Flight` (`earlier_result`), `Project::result_file`, `summary`, `safe_name`, `path_key`, `default_location`, `dropped_folders`, `Own`, `State`, `Issue`, `AddError`, `check_flight`, `leftovers`, `CUT`, `OUTPUT`.
- `yaml`: `FileError` dan `Reason` (alasan milik aplikasi bertipe, supaya bisa diterjemahkan).
- `station`: `look` (membaca, di thread pemeriksa), `station` (hanya menghitung), `Looks`, `Station`, `BaseReport`, `BaseFile`, `AutoBase`, `Position`, `Area`, `Output`, `LONG_BASELINE_M`, `LOW_COVERAGE`. Tidak ada tipenya yang mengimplementasikan `Debug`.
- `open`: `path` dan `command`, membuka berkas dengan program bawaan sistem (Windows `rundll32 url.dll,FileProtocolHandler`, macOS `open`, Linux `xdg-open`), tanpa shell.
- `job`: `Export`, `ExportItem`, `Outcome`, `Job` (langkah perintah, folder sementara dan akhir), `command`, `cli_beside_exe`, `Batch` (antrean: `new`, `again`, `waiting`, `tick`, `cancel`, `cancelling`, `position`, `step`, `flight`, `progress`, `elapsed`, `is_finished`), `KEPT`, `NOT_DELETED`, `Spawner`, `Wake`.

## Layar
- **Rel ikon** (selalu tampil): Beranda (menutup proyek setelah menyimpannya; bila gagal disimpan, proyek tetap terbuka dan catatannya menawarkan "Tutup tanpa menyimpan", begitu juga saat jendela ditutup), Impor (langsung membuka dialog pilih folder, bisa beberapa sekaligus), Trajektori, Strip adjustment, Pewarnaan, dan di bawah Ekspor LAS/LAZ serta Pengaturan. Tanpa proyek hanya Beranda dan Pengaturan yang aktif.
- **Beranda**: judul "Proyek" dengan jumlah proyek tersimpan, lalu di kanan kolom cari (nama atau folder), "Buka proyek" (langsung membuka dialog folder; folder tanpa berkas proyek menghasilkan catatan galat), dan "Proyek baru". Formulir proyek baru berisi nama, lokasi (bawaan `Documents/RUSTATION` di folder pengguna: `USERPROFILE` di Windows, `HOME` di OS lain; kosong bila tidak diketahui), dan folder hasilnya `<lokasi>/<nama aman>`. Nama aman: `<>:"/\|?*` dan karakter kendali menjadi `_`, spasi di awal serta titik dan spasi di akhir dibuang, nama cadangan Windows (`CON`, `NUL`, ...) diberi akhiran `_`. Nama proyek sendiri disimpan seperti diketik.
- **Kartu proyek** (280 x 132): ikon folder, nama (dipotong), jumlah penerbangan, waktu perubahan berkas proyek dalam UTC (diberi label UTC), dan folder (dipotong di tengah). Seluruh kartu satu widget berfokus: klik, Enter, atau Spasi membuka. Klik kanan atau tombol "..." menawarkan "Buka" dan "Hapus dari daftar" (folder tidak dihapus). Kartu dibaca di thread sendiri hanya dari berkas proyek dan waktu ubahnya. Proyek yang tidak bisa dibaca menampilkan alasannya dengan warna galat dan tetap bisa dihapus dari daftar. Tanpa proyek: ikon, "Belum ada proyek", petunjuk, dan tombol "Proyek baru".
- **Dialog berkas** (ADR-015): tombol "Pilih..." di samping setiap kolom jalur (folder keluaran, impor, lokasi proyek baru, RTKLIB, dan semua kolom jalur opsi), dengan nama aksesibel yang memuat nama kolom. Dialog dibuka dari `logic`, bukan saat menggambar, dimulai di folder yang sudah diketik (atau induknya) bila jalurnya lengkap, dan pembatalan tidak mengubah apa pun. Hasilnya disimpan dan diperiksa seperti isian yang ditinggalkan. Kolom teks tetap ada.
- **Seret-lepas**: berkas `.sbg`, `.hesai`, atau `.ys` berarti folder yang memuatnya; folder yang sama dihitung sekali. Tanpa proyek terbuka, folder proyek dibuka; folder lain mengisi formulir proyek baru sehingga hasilnya folder itu; akar drive atau nama yang akan diubah `safe_name` hanya membuka formulirnya.
- **Ruang kerja**: panel proyek (nama, folder keluaran, penerbangan, impor, catatan sisa `_unfinished_`) yang bisa digulir dengan "Proses semua" tetap di bawah; penampil 3D di kanan, timeline di bawah penampil (tinggi awal 150, bisa diubah sampai setengah ruang kerja; hanya bila cloud punya segmen).
- **Hasil di penampil**: memilih penerbangan memuat `<made_in, atau output>/<folder dari baris report "output: ">/<name>.laz`. Berkas dimuat saat pilihan atau jalur itu berubah dan saat proses penerbangan terpilih berakhir, tidak setiap frame; mengeklik penerbangan lagi mengulang pemuatan yang gagal. Nama folder dari laporan yang memuat pemisah jalur atau diawali `_unfinished_` diabaikan. Berkas yang sudah tidak ada disebut di area penampil.
- **Dialog** (modal, daftar halaman di kiri, isi digulir, "Tutup" selalu tampak; Ekspor tanpa daftar halaman): Trajektori (Sumber, Base, Payload/opsi PPK, Ringkasan, dengan tombol "Kembali" dan "Lanjut" di kaki dialog), Ekspor LAS/LAZ, Strip adjustment (adjustment, GCP, sudut pindai), Pewarnaan (Sumber warna), Pengaturan (Umum, Kalibrasi, LiDAR, Kamera; tanpa proyek Umum, LiDAR, Kamera). Halaman trajektori, pewarnaan, dan kalibrasi memilih "Seluruh proyek" atau satu penerbangan. Tanpa proyek hanya Pengaturan (Umum, LiDAR, Kamera). Escape atau "Tutup" menutup; proyek dan pengaturan disimpan saat itu, juga bila kursor masih di kolom. Fokus masuk ke daftar halaman saat dibuka dan kembali ke tombol asal saat ditutup.
- **Kartu progres**: di tengah, latar diredupkan dan dikunci dari mouse dan keyboard; fokus di "Batalkan" (atau "Lanjutkan pemrosesan" pada konfirmasi tutup).
- **Pesan** (galat, pengaturan belum lengkap): di atas layar yang terbuka, atau di dalam dialog dan kartu progres, dengan judul berupa kata dan tombol tutup.

## Penerbangan lama
- Beranda punya dua tab di bawah judul: "Proyek" dan "Penerbangan lama" (peran aksesibel tab, dengan status terpilih). Kolom cari di judul melayani keduanya; di tab kedua ia menyaring menurut nama, jalur, atau nama proyek.
- Folder data disimpan di `data_folders`. "Tambah folder data" memakai dialog folder; tiap folder bisa dihapus dari daftar (tidak ada yang disentuh di disk); "Pindai ulang" memindai lagi.
- Pemindaian berjalan di thread sendiri dan hasilnya muncul bertahap. Penerbangan adalah folder yang lolos `check_flight`. Folder data diperiksa sampai 3 tingkat di bawahnya, melebar lebih dulu; folder penerbangan tidak dimasuki; symlink dan junction tidak diikuti; folder yang tidak bisa dibaca dilewati. Paling banyak 5000 folder per pemindaian; bila tercapai, layar mengatakannya. Meninggalkan tab, membuka proyek, atau memindai ulang membuang pemindaian lama (dibatalkan secara kooperatif).
- Baris, terbaru dulu (tanpa tanggal di akhir): kotak centang, nama folder (jalur lengkap di tooltip), waktu UTC, ukuran `.sbg` + `.hesai` + `.ys`, ada tidaknya `.sbet`/`sbet_*.out` dan `.las`/`.laz` di folder itu, dan proyek terakhir yang sudah memuatnya. Waktu diambil dari log UTC pertama di `.sbg` yang layak menjadi acuan jam, dalam 8 MiB pertama; bila tidak ada, "-". Koordinat dan nama tempat tidak ditampilkan. Hanya baris yang terlihat yang digambar.
- "Tambah ke proyek": pilih proyek terakhir yang terbaca, atau proyek baru (formulir yang sudah ada; penerbangan diimpor setelah proyek dibuat). Memakai jalur impor biasa, lalu proyek terbuka.

## Isi kalibrasi
- Halaman LiDAR dan Kamera di Pengaturan menampilkan, hanya untuk dilihat, berkas `.profile` atau `.camera` di folder yang berlaku: folder yang diketik (proyek, atau penerbangan yang punya pengaturan sendiri), atau folder bawaan penerbangan. Penerbangannya adalah yang dipilih di "Pengaturan untuk", atau yang dipilih di ruang kerja; tanpa keduanya, pengaturan proyek dengan folder bawaan penerbangan pertama. "Pilih..." melihat folder lain dan tidak disimpan. Di atasnya tetap ada kolom nilai ketikan, bila dipilih.
- Berkas ditandai "dipakai pemrosesan" bila ia satu-satunya (aturan `find_one` di CLI); lebih dari satu disebut ambigu; berkas kamera yang tidak memuat tepat satu kamera disebut akan ditolak. Bila penimpaan kalibrasi aktif, halaman mengatakannya.
- LiDAR: set yang dipakai, boresight dan lever arm global, dan tabel 32 beam. Kamera: ukuran citra, pemasangan, intrinsik, dan time offset. Nama, pemindai, dan tanggal tidak diekspos parser, jadi hanya nama berkas yang tampil, dengan setiap deret angka disamarkan kecuali 2 terakhir.
- Berkas dibaca dan diurai di thread latar (paling banyak 50 per folder, 1 MiB per berkas). Nilai hanya tampil di layar: tidak masuk log, pesan galat, pengaturan, atau berkas proyek. Galat hanya memuat jalur kunci atau alasan I/O, tanpa nama berkas.

## Trajektori (8e)
- **Sumber**: EKF `.sbg`, trajektori sendiri, atau berkas SBET (`trajectory: file`, `sbet_file`; filter `.sbet`, `.out`). Berkas SBET menjadi `process --trajectory <berkas>` tanpa langkah `sbet`. Satu berkas boleh dipakai beberapa penerbangan (SBET satu misi): tiap penerbangan diperiksa cakupannya sendiri. Label "Sumber trajektori" di halaman ini hanya nama aksesibel kelompok pilihannya.
- **Pemeriksaan SBET**: berkas harus terbaca seperti oleh pipeline (`ins::sbet_trajectory`, minggu GPS dari awal trajektori `.sbg`) dan beririsan dengan rentang waktu trajektori EKF `.sbg`; selain itu proses ditolak. Cakupan di bawah `LOW_COVERAGE` (50%, waktu di darat ikut dihitung) hanya peringatan. Bila `.sbg` tidak terbaca, tidak diperiksa (pipeline gagal di `.sbg`).
- **Berkas obs base**: bila kolom kosong, `gnss::find_base_obs` (aturan pipeline) di folder penerbangan; tidak ada atau lebih dari satu memblokir proses. Ada tombol "Pakai berkas ini". Header dibaca: tinggi antena (dengan keterangan dipakai atau tidak), `MARKER NAME` bila ada, dan rentang epoch terhadap penerbangan (RINEX 3; peringatan bila tidak mencakup).
- **Pemeriksaan posisi** terhadap `APPROX POSITION XYZ`: header hanya perkiraan, jadi tanda lintang atau bujur yang berlawanan memblokir proses hanya bila jaraknya di atas 1 km dan area terbang membenarkan (base menjadi lebih dekat ke area terbang bila tanda itu dibalik); bila area tidak diketahui atau tidak membenarkan, hanya peringatan; lebih dari 1 km: peringatan dengan jarak; sama sampai 7 desimal (yang ditampilkan form): peringatan bahwa posisi header hanya perkiraan; header tanpa posisi: dikatakan tidak diperiksa. Baseline ke rata-rata posisi trajektori `.sbg`; di atas 30 km peringatan berwarna galat. Hanya jarak dan tanda yang ditampilkan.
- **Tempel**: menempel "lintang, bujur" atau "lintang, bujur, tinggi" di kolom lintang menimpa lintang dan bujur (`options::paste_position`); tinggi ditimpa bila ada di tempelan, dan dikosongkan dengan keterangan bila tidak ada, supaya dua stasiun tidak tercampur. Yang dibaca adalah teks papan klip, bukan isi kolom. Lintang dan bujur harus memuat titik desimal, huruf belahan, atau tanda derajat, sehingga koma desimal tidak pernah dibaca sebagai pemisah. `parse_coordinate` sendiri tidak menerima koma desimal.
- **Datum** (`base_datum`): hanya keterangan yang disimpan di proyek; tidak masuk `canonical`, tidak diteruskan ke CLI, tidak membuat hasil kedaluwarsa.
- **Ringkasan**: yang kurang per penerbangan, status alat RTKLIB (aturan pencarian `Rtklib`), dan "Buka laporan trajektori" bila hasil penerbangan terpilih punya `<name>_sbet_report.html`.
- Semua pembacaan (`station::look`) berjalan di thread pemeriksa; berkas yang ukuran dan waktu ubahnya sama tidak dibaca ulang, kecuali pembacaan yang gagal saat "Proses" ditekan. Satu pemeriksaan pada satu waktu; perubahan selama itu menunggu yang berjalan selesai.

## Ekspor LAS/LAZ
- Dialog memilih penerbangan selesai yang berkas hasilnya ada, format LAS atau LAZ, folder tujuan (jalur lengkap), dan timpa (bawaan mati). Tiap penerbangan menjalankan `rustation convert <hasil> -o <tujuan>/<name>.<ext> [--overwrite] --progress` berurutan, dengan kartu progres yang sama.
- Dialognya tanpa daftar halaman; "Ekspor" ada di samping "Tutup", dan fokus awal di "Tutup". Pemeriksaan sumber sama dengan tujuan, pembuatan folder, dan ukuran hasil berjalan di thread ekspor; "Batalkan" sebelum anak dijalankan selesai seketika, juga bila drive jaringan menggantung.
- Keadaan dan laporan penerbangan tidak diubah. Tujuan yang sama dengan berkas sumber ditolak. Batal (atau menutup aplikasi setelah konfirmasi) membunuh anak dan menghapus hanya `<name>.<ext>.tmp-<pid anak>`. Hasil per penerbangan: selesai dengan ukuran, atau galatnya.

## Penampil 3D
- Jendela harus memakai renderer wgpu dengan `NativeOptions::depth_buffer = 32`.
- Berkas dibaca lewat `rustation_lasio::read_cloud` di thread latar; buffer GPU (paling banyak 2 juta titik per buffer, 20 byte per titik) juga dibuat di thread itu. Muatan baru, `clear`, atau membuang `Viewer` membatalkan yang sedang berjalan. Pipeline dibuat sekali; muatan baru hanya mengganti buffer, dan buffer lama dibuang saat muatan dimulai. Thread yang panic tetap membangunkan UI, yang menampilkan pesan bahwa pemuatan berhenti.
- Mode warna diganti lewat uniform tanpa mengunggah ulang: tinggi (viridis, CC0), intensitas (abu-abu), jalur terbang dan nomor return (Okabe-Ito, abu-abu menggantikan hitam, berulang tiap 8), RGB (hanya bila berkas berwarna; bawaan bila ada, selain itu tinggi). Rentang tinggi dan intensitas memakai persentil 1 sampai 99 dari titik yang dimuat. Bila kanal warna terbesar dari titik yang dimuat paling besar 255, berkas dianggap menyimpan warna 8 bit dan byte bawah yang dipakai; selain itu byte atas. Legenda dibatasi pada ruang di bawah bilah tampilan dan bisa digulir.
- Titik berupa quad 2 piksel logis (bawaan), atau titik 1 piksel fisik.
- Navigasi: seret kiri memutar, seret kanan atau tengah menggeser, roda memperbesar; tombol tampak atas (utara di atas, timur di kanan), perspektif, dan paskan. Bila penampil berfokus: panah memutar, Shift+panah menggeser, `+`/`-` memperbesar. Klik ganda untuk memilih pusat putar belum ada.
- Koordinat kamera `f64` relatif terhadap origin cloud sampai matriks akhir.
- Vertex (20 byte): posisi, `attr`, dan warna. `attr`: bit 0..16 intensitas, 16..24 indeks segmen, 24..28 nomor return, 28..31 slot warna jalur. Segmen yang diisolasi dikirim sebagai uniform; titik segmen lain dipindah ke luar volume klip, tanpa mengunggah ulang.

## Timeline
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
