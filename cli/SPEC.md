# SPEC: rustation-cli

## Tujuan
Biner `rustation`: antarmuka baris perintah untuk seluruh alur, dari berkas mentah sampai LAS berwarna. Subcommand: `info` (v0.1 langkah 1) dan `process` (langkah 2.5).

## API publik
Biner `rustation`:
- `--version` / `-V`: mencetak `rustation <versi>` dan keluar dengan kode 0.
- `--help` / `-h`, atau tanpa argumen: mencetak usage dan keluar dengan kode 0.
- `info <path> [--overrides <yaml>]`: ringkasan satu berkas atau satu folder penerbangan. Keluaran teks `kunci: nilai`, dikelompokkan per bagian (`[sbg]`, `[hesai]`, `[ys]`, `[ys body]`, `[calibration]`). Waktu GPST ditulis `week W sow S`, waktu paket Hesai sebagai teks UTC.
  - Berkas: jenis menurut ekstensi (`.sbg`, `.hesai`, `.ys`, `.profile`, `.camera`); ekstensi lain adalah galat pemakaian. Berkas dipindai penuh secara streaming (`.hesai` sekitar 7-8 GB). `.ys`: header dibaca dari 64 KiB pertama, lalu body (aliran sbgECom) diringkas seperti `.sbg`.
  - Folder: tepat satu `*.sbg`, `*.hesai`, dan `*.ys` di akar (tidak ada: `file: missing`; lebih dari satu: galat), kalibrasi di `calibration/LiDAR/*.profile` dan `calibration/Camera/*.camera`.
  - `--overrides <yaml>`: berkas penimpaan kalibrasi, diterapkan ke kalibrasi yang ditemukan; keluaran memuat `overrides: applied` atau `overrides: none`. Pada satu berkas selain `.profile`/`.camera` ia adalah galat pemakaian.
  - Ringkasan `.sbg`: hitungan frame (valid, byte terlewat, galat CRC/ETX), frame per id, galat dekode, jumlah event (entri `event_offsets_us`, satu per event), hasil fit jam (titik ikat, outlier, residual maksimum, leap second, atau pesan galat) dan rentang waktu IMU dalam GPST. Ringkasan `.hesai`: hitungan paket (valid, rusak, ekor terpotong, celah urutan), paket per mode return, rpm minimum/maksimum, waktu UTC paket pertama dan terakhir.
- `process <folder_penerbangan> -o <out.laz|out.las> [--calib <folder_lidar>] [--zone <1..60><N|S>] [--overrides <yaml>] [--scan-angle <deg>] [--from <s> --to <s>]`: folder penerbangan (satu `*.sbg` dan satu `*.hesai`) menjadi LAS 1.4 PDRF 6 (tanpa warna) atau LAZ, terproyeksi UTM WGS84, satu proses, satu utas.
  - `-o` wajib; ekstensi (tidak peka huruf besar) `.laz` atau `.las` memilih format, ekstensi lain galat pemakaian.
  - `--calib`: folder dengan tepat satu `*.profile`; bawaan `<folder_penerbangan>/calibration/LiDAR`. `--overrides`: `Overrides::apply_lidar`.
  - `--zone`: mis. `48S`, `7N`. Bawaan: zona dari pose di tengah rentang trajektori (satu zona per penerbangan).
  - `--scan-angle <deg>`: hanya return dengan |sudut pindai| <= deg (0 < deg <= 180) yang ditulis; sudut = sudut lintas-jalur `Georeferencer::scan_angle_rad`. Bawaan: tanpa batas.
  - `--from`/`--to`: detik sejak awal trajektori (`>= 0`, `from < to`, keduanya opsional). Jendela inklusif: return dengan waktu di luar [from, to] dibuang; pembacaan berhenti setelah paket valid pertama yang waktunya lebih dari 1 detik melewati `to`; paket yang lebih dari 1 detik sebelum `from` dilewati tanpa diurai menjadi return (tidak masuk `returns`).
  - Pemetaan titik: x/y = easting/northing, z = tinggi elipsoid, waktu = GPST return, intensitas = reflektivitas x 256, nomor return seperti dari parser, sudut pindai = sudut lintas-jalur, `point_source_id` 0. Offset koordinat = pose tengah dalam zona terpilih, dibulatkan ke 1 km, WKT dan EPSG dari zona. Tanggal pembuatan berkas = tanggal UTC paket dari titik pertama yang ditulis (return itu di dalam trajektori, jadi bukan tanggal virtual sebelum lock GNSS; bukan jam sistem), sehingga keluaran deterministik.
  - Keluaran stdout setelah sukses, hanya hitungan: `packets`, `packets_bad_utc`, `returns`, `outside_window`, `scan_angle_dropped`, `outside_trajectory`, `points_written`, `crs: EPSG:<kode>`, `seconds`. Identitas: `returns = outside_window + scan_angle_dropped + outside_trajectory + points_written`. Urutan penyaringan: jendela waktu, sudut pindai, trajektori.
  - Galat pemakaian (kode 2) dicek sebelum berkas dibaca: opsi ganda atau tak dikenal, nilai hilang atau bukan angka, zona di luar 1..60 atau hemisfer bukan N/S, `--scan-angle` di luar (0, 180], `--from` >= `--to`, ekstensi keluaran salah. Tanpa satu pun titik di dalam trajektori dan jendela: galat (kode 1), berkas tidak dibuat. Galat setelah titik pertama meninggalkan berkas keluaran tidak lengkap.
- `ppk <folder_penerbangan> -o <out.pos> --base-llh <lat,lon,h_ellipsoid> [--base-obs <berkas>] [--snr-mask <dB-Hz>|off] [--base-ant-h <meter>|header] [--base-height ellipsoid|orthometric] [--geoid-n <meter>]`: PPK lewat RTKLIB-EX untuk satu folder penerbangan (satu `*.sbg`), dengan fix % seluruh penerbangan dan per jalur terbang.
  - `-o` wajib, ekstensi `.pos` (tidak peka huruf besar). `--base-llh` wajib: derajat, derajat, meter tinggi elipsoid, dipisah koma; |lat| <= 90, |lon| <= 180, semuanya hingga; selain itu galat pemakaian (kode 2). `--base-llh` adalah posisi penanda tanah base (seperti `APPROX POSITION XYZ`). Nilainya tidak pernah ditampilkan, juga di galat pemakaian ("--base-llh is malformed").
  - `--base-height ellipsoid|orthometric` (bawaan `ellipsoid`): jenis tinggi di `--base-llh`. `orthometric` berarti h adalah H ortometrik; wajib disertai `--geoid-n <meter>` (undulasi geoid N, hingga, |N| < 150) dan h elipsoid = H + N. `--geoid-n` tanpa `orthometric`, atau `orthometric` tanpa `--geoid-n`: galat pemakaian (kode 2). Model geoid otomatis belum didukung (butir terbuka). Ringkasan mencetak `base_height_type: ellipsoid|orthometric` (N boleh tampil).
  - `--base-ant-h`: tinggi antena base di atas penanda, diteruskan ke RTKLIB sebagai `ant2-antdele/n/u`. Bawaan `header`: `gnss::antenna_delta` membaca `ANTENNA: DELTA H/E/N` dari berkas base obs dan memakai [E, N, H]; bila barisnya tidak ada: galat pemakaian (kode 2) yang meminta `--base-ant-h <meter>` (0 bila `--base-llh` sudah titik acuan antena). Angka berarti [0, 0, h] (tinggi vertikal), hingga dan |h| < 100 m; selain itu galat pemakaian. Dicek sebelum RTKLIB dicari.
  - `--base-obs`: bawaan satu-satunya berkas RINEX obs di folder penerbangan (ekstensi `.yyo` = dua digit tahun lalu `o`, seperti `.26o`/`.26O`, atau `.obs`, tidak peka huruf besar); tidak ada atau lebih dari satu: galat (kode 1). `--snr-mask`: angka hingga di (0, 100) dB-Hz atau `off`; bawaan dari `PpkConfig` (35).
  - RTKLIB-EX dicari lewat `RUSTATION_RTKLIB` atau `rtklib/` di samping biner; tidak ada: galat (kode 1). Batas waktu 10 menit per alat.
  - Berkas antara di `<out_stem>_ppk/` di samping keluaran: `rover.ubx`, `rover.obs`, `rover.nav`, `solution.pos` (hasil RTKLIB; `-o` adalah salinannya), `solution.pos.conf` (memuat posisi base), `solution_events.pos`. Folder ini diperlakukan seperti data penerbangan.
  - Jalur terbang: `geo::survey_lines` pada trajektori EKF dari `.sbg` yang sama. Fix % per jalur = epoch `.pos` dengan waktu di [t0, t1] jalur.
  - Keluaran stdout setelah sukses, hitungan dan persen saja: `epochs`, `base_antenna_h_m: <m, 3 desimal>`, `base_antenna_source: header|manual` (bukan data sensitif), `fix_pct`, `float_pct`, `single_pct` (seluruh penerbangan), `lines: <n>`, satu baris per jalur `line <k>: start_s <detik sejak awal trajektori, 1 desimal> duration_s <d> epochs <n> fix_pct <p>`, `lines_fix_pct` (semua epoch di dalam jalur mana pun), `seconds`. Tanpa posisi. Galat: tidak ada keluaran di stdout.
- Argumen lain: mencetak galat dan usage ke stderr, lalu keluar dengan kode 2.

## Invariant
- `cli` hanya merangkai crate inti (parse, geo, gnss, lasio, time); matematika dan logika pemrosesan (georeferensi, proyeksi, sudut pindai, kalender) tetap di crate inti. Di sini hanya argumen, urutan pemanggilan, penyaringan hitungan, dan teks keluaran.
- Kode keluar: 0 sukses, 1 galat baca atau parse (pesan memakai `Display` galat bertipe: offset byte atau jalur kunci), 2 pemakaian salah. Galat tidak pernah panic, dan tidak ada keluaran parsial ke stdout saat galat.
- Sensitivitas: nilai kalibrasi (boresight, lever arm, intrinsik, time offset), nama berkas kalibrasi (memuat nomor seri), lever arm `.ys`, tabel sudut Hesai, posisi EKF, dan teks header tidak pernah dicetak, termasuk di pesan galat. `--base-llh`, posisi base, kolom posisi `.pos`, dan posisi trajektori tidak pernah dicetak; ringkasan `ppk` hanya hitungan dan persen. Ringkasan `process` hanya memuat hitungan dan kode EPSG: tanpa posisi, bounding box, atau nilai kalibrasi. Kalibrasi hanya tampil sebagai ringkasan (set terpilih, jumlah beam dan kamera, ukuran citra) dan pola `calibration/LiDAR/*.profile`. Nama berkas penerbangan (`YS-<tanggal>`) boleh tampil. Tes memastikan angka sentinel dan nomor seri palsu tidak muncul di stdout/stderr.

## Non-goals
- Pustaka parsing argumen: argumen `info` di-parse tangan; pertimbangkan pustaka bila subcommand bertambah.
- Teks pesan berbahasa Indonesia sebelum ADR bahasa UI (AGENTS.md §4).

## Rujukan
AGENTS.md §4, §9; ROADMAP.md v0.1 langkah 1
