# SPEC: rustation-cli

## Tujuan
Biner `rustation`: antarmuka baris perintah untuk seluruh alur, dari berkas mentah sampai LAS berwarna. Subcommand pertama, `info`, ada sejak v0.1 langkah 1.

## API publik
Biner `rustation`:
- `--version` / `-V`: mencetak `rustation <versi>` dan keluar dengan kode 0.
- `--help` / `-h`, atau tanpa argumen: mencetak usage dan keluar dengan kode 0.
- `info <path> [--overrides <yaml>]`: ringkasan satu berkas atau satu folder penerbangan. Keluaran teks `kunci: nilai`, dikelompokkan per bagian (`[sbg]`, `[hesai]`, `[ys]`, `[ys body]`, `[calibration]`). Waktu GPST ditulis `week W sow S`, waktu paket Hesai sebagai teks UTC.
  - Berkas: jenis menurut ekstensi (`.sbg`, `.hesai`, `.ys`, `.profile`, `.camera`); ekstensi lain adalah galat pemakaian. Berkas dipindai penuh secara streaming (`.hesai` sekitar 7-8 GB). `.ys`: header dibaca dari 64 KiB pertama, lalu body (aliran sbgECom) diringkas seperti `.sbg`.
  - Folder: tepat satu `*.sbg`, `*.hesai`, dan `*.ys` di akar (tidak ada: `file: missing`; lebih dari satu: galat), kalibrasi di `calibration/LiDAR/*.profile` dan `calibration/Camera/*.camera`.
  - `--overrides <yaml>`: berkas penimpaan kalibrasi, diterapkan ke kalibrasi yang ditemukan; keluaran memuat `overrides: applied` atau `overrides: none`. Pada satu berkas selain `.profile`/`.camera` ia adalah galat pemakaian.
  - Ringkasan `.sbg`: hitungan frame (valid, byte terlewat, galat CRC/ETX), frame per id, galat dekode, jumlah event (entri `event_offsets_us`, satu per event), hasil fit jam (titik ikat, outlier, residual maksimum, leap second, atau pesan galat) dan rentang waktu IMU dalam GPST. Ringkasan `.hesai`: hitungan paket (valid, rusak, ekor terpotong, celah urutan), paket per mode return, rpm minimum/maksimum, waktu UTC paket pertama dan terakhir.
- Argumen lain: mencetak galat dan usage ke stderr, lalu keluar dengan kode 2.

## Invariant
- `cli` hanya memanggil crate inti; tidak ada logika pemrosesan di sini.
- Kode keluar: 0 sukses, 1 galat baca atau parse (pesan memakai `Display` galat bertipe: offset byte atau jalur kunci), 2 pemakaian salah. Galat tidak pernah panic, dan tidak ada keluaran parsial ke stdout saat galat.
- Sensitivitas: nilai kalibrasi (boresight, lever arm, intrinsik, time offset), nama berkas kalibrasi (memuat nomor seri), lever arm `.ys`, tabel sudut Hesai, posisi EKF, dan teks header tidak pernah dicetak, termasuk di pesan galat. Kalibrasi hanya tampil sebagai ringkasan (set terpilih, jumlah beam dan kamera, ukuran citra) dan pola `calibration/LiDAR/*.profile`. Nama berkas penerbangan (`YS-<tanggal>`) boleh tampil. Tes memastikan angka sentinel dan nomor seri palsu tidak muncul di stdout/stderr.

## Non-goals
- Pustaka parsing argumen: argumen `info` di-parse tangan; pertimbangkan pustaka bila subcommand bertambah.
- Teks pesan berbahasa Indonesia sebelum ADR bahasa UI (AGENTS.md §4).

## Rujukan
AGENTS.md §4, §9; ROADMAP.md v0.1 langkah 1
