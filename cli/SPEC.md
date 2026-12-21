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
- Argumen lain: mencetak galat dan usage ke stderr, lalu keluar dengan kode 2.

## Invariant
- `cli` hanya merangkai crate inti (parse, geo, lasio, time); matematika dan logika pemrosesan (georeferensi, proyeksi, sudut pindai, kalender) tetap di crate inti. Di sini hanya argumen, urutan pemanggilan, penyaringan hitungan, dan teks keluaran.
- Kode keluar: 0 sukses, 1 galat baca atau parse (pesan memakai `Display` galat bertipe: offset byte atau jalur kunci), 2 pemakaian salah. Galat tidak pernah panic, dan tidak ada keluaran parsial ke stdout saat galat.
- Sensitivitas: nilai kalibrasi (boresight, lever arm, intrinsik, time offset), nama berkas kalibrasi (memuat nomor seri), lever arm `.ys`, tabel sudut Hesai, posisi EKF, dan teks header tidak pernah dicetak, termasuk di pesan galat. Ringkasan `process` hanya memuat hitungan dan kode EPSG: tanpa posisi, bounding box, atau nilai kalibrasi. Kalibrasi hanya tampil sebagai ringkasan (set terpilih, jumlah beam dan kamera, ukuran citra) dan pola `calibration/LiDAR/*.profile`. Nama berkas penerbangan (`YS-<tanggal>`) boleh tampil. Tes memastikan angka sentinel dan nomor seri palsu tidak muncul di stdout/stderr.

## Non-goals
- Pustaka parsing argumen: argumen `info` di-parse tangan; pertimbangkan pustaka bila subcommand bertambah.
- Teks pesan berbahasa Indonesia sebelum ADR bahasa UI (AGENTS.md §4).

## Rujukan
AGENTS.md §4, §9; ROADMAP.md v0.1 langkah 1
