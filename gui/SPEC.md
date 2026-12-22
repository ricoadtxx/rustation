# SPEC: rustation-gui

## Tujuan
Aplikasi desktop `rustation-gui` (egui/eframe, ADR-005). Langkah 7a: pengaturan, beranda proyek, impor banyak penerbangan, pemrosesan berurutan yang bisa dilanjutkan, overlay progres, dan tampilan hasil. Langkah 7b: wizard trajektori, pengaturan kalibrasi, GCP, strip adjustment, dan batas sudut pindai. Penampil point cloud 3D menyusul (7c). Desain visual menyusul sebagai langkah tersendiri.

## API publik
Biner `rustation-gui` (tanpa argumen; build release memakai subsistem `windows`). Ia membutuhkan biner `rustation` di folder yang sama.

Pustaka (tidak bergantung pada egui):
- `text`: `Lang { Id, En }` (bawaan `Id`), `Text` dengan `get(lang)`, dan fungsi bertipe untuk teks bernilai (ADR-013). Tidak ada string UI di luar modul ini.
- `settings`: `Settings { lang, rtklib, recent }` dengan `default_path`, `load`, `save`, `remember`.
- `options`: `Field`, `Group`, `Values`, `relevant`, `canonical`, `check` (`Problem`), `parse_coordinate`, `override_yaml`, `sbet_args`, `process_args`.
- `project`: `Project` (`create`, `open`, `save`, `add_flight`, `effective`, `outdated`), `Flight`, `State`, `Issue`, `AddError`, `check_flight`, `leftovers`.
- `yaml`: `FileError` dan `Reason` (alasan milik aplikasi bertipe, supaya bisa diterjemahkan).
- `job`: `Job` (langkah perintah, folder sementara dan akhir), `command`, `cli_beside_exe`, `Batch` (antrean: `new`, `again`, `waiting`, `tick`, `cancel`, `cancelling`, `position`, `step`, `flight`, `progress`, `elapsed`, `is_finished`), `KEPT`, `Spawner`, `Wake`.

## Berkas
Pengaturan: `%APPDATA%\RUSTATION\settings.yaml`; di OS lain `$XDG_CONFIG_HOME/RUSTATION/settings.yaml` atau `~/.config/RUSTATION/settings.yaml`. Kunci: `language` (`id`/`en`), `rtklib` (folder, boleh kosong; diteruskan sebagai `RUSTATION_RTKLIB`), `recent` (paling banyak 10 folder proyek). Berkas rusak: galat, bawaan dipakai, salinan disimpan sebagai `settings.bad`.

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
    trajectory: {...}   # hanya bila penerbangan punya pengaturan trajektori sendiri
    calib: {...}        # sama, untuk kalibrasi
    used: {...}         # opsi yang dipakai hasil terakhir yang selesai
```

(Aplikasi menulisnya dalam gaya flow YAML dengan semua teks berkutip ganda.) Berkas versi 1 (7a) tetap dibaca; yang ditulis selalu versi 2. Kunci opsi adalah `Field::key`; kunci tak dikenal adalah galat. Kunci yang tidak ada berarti bawaan. Berkas proyek memuat koordinat base dan nilai kalibrasi yang diketik: perlakukan seperti data penerbangan.

Berkas dibaca secara defensif: maksimal 4 MiB, kedalaman 8, tanpa alias, satu dokumen; `name` tidak boleh memuat pemisah jalur atau diawali `_unfinished_` (tidak peka huruf besar). Masukan salah menghasilkan galat bertipe yang menyebut berkas, tidak pernah panic. Sebelum menulis, teks hasil diurai ulang dan dibandingkan dengan nilainya (juga batas 4 MiB); bila tidak sama, galat dan berkas lama tidak disentuh. Penulisan lewat berkas sementara, `sync_all`, lalu rename.

## Pengaturan pemrosesan
- **Trajektori** (proyek, bisa diganti per penerbangan): EKF dari `.sbg` (bawaan) atau trajektori sendiri (`rustation sbet`, lalu `process --trajectory`). Koordinat base: derajat desimal atau derajat-menit-detik dengan N/S/E/W atau U/S/T/B; nilai yang terbaca ditampilkan di bawah kolom. Tinggi elipsoid atau ortometrik (N diketik atau dari `.sbg`), tinggi antena (header RINEX atau diketik), berkas obs base (otomatis atau dipilih), SNR mask.
- **Kalibrasi** (proyek, bisa diganti per penerbangan): dari penerbangan (bawaan) atau `--calib`; penimpaan dari berkas YAML (`--overrides`) atau nilai yang diketik, yang ditulis sebagai `<name>_overrides.yaml` di folder hasil. Nilai LiDAR yang diketik memilih set `mounting-parameters` (satu pemasangan untuk semua beam).
- **Pemrosesan** (proyek): `--gcp`, `--adjust`, `--scan-angle`.
- Isian divalidasi di bawah kolomnya; "Proses" menolak pengaturan yang belum lengkap. Galat dan hasil tidak memuat koordinat base atau nilai kalibrasi.
- Bila pengaturan yang berpengaruh berubah, penerbangan selesai menawarkan "Proses lagi"; hasil lama tetap ada. Isi berkas GCP atau penimpaan yang berubah di luar aplikasi tidak terdeteksi.
- Tiap halaman adalah satu fungsi di `gui/src/view/` dengan keadaan di `Form`, supaya bisa dipindah ke dialog.

## Invariant
- Logika aplikasi tidak bergantung pada egui.
- Pipeline dijalankan sebagai proses anak `rustation` (ADR-005). `gui` tidak menyalin logika pipeline dan tidak memanggil crate inti untuk memproses. Di Windows anak tidak membuka jendela konsol.
- Satu anak pada satu waktu. `running` yang ditemukan saat proyek dibuka menjadi `interrupted`. "Proses semua" melewati yang `done` dan penerbangan yang foldernya tidak memuat tepat satu `.sbg`, `.hesai`, dan `.ys` di akar.
- Semua langkah menulis ke folder `<output>/_unfinished_<name>_<pid>-<n>/` dengan nama berkas akhir (`<name>.laz`, `.sbet`, `_smrmsg.out`, `_ppk/`, `_adjust.txt`, ...). Folder itu dibuat dengan `create_dir` (bentrok adalah galat), lalu di-rename menjadi `<output>/<name>/` (atau `<name>_<k>`) hanya setelah semua langkah sukses. Hasil yang sudah ada tidak pernah ditimpa.
- Aplikasi hanya menghapus folder yang dibuat proses itu sendiri, saat gagal atau batal. Folder `_unfinished_` sisa proses lain ditampilkan di layar proyek dan tidak pernah dihapus.
- Bila rename gagal, folder hasil yang lengkap dipertahankan dan jalurnya disebut di hasil penerbangan.
- Batal, menutup jendela (setelah konfirmasi), atau membuang `Batch` membunuh anak beserta seluruh turunannya (Windows: `taskkill /T /F`; Unix: process group) dan menunggunya. Bila GUI sendiri dimatikan paksa, anak tidak ikut dibunuh; hasilnya tetap bernama `_unfinished_`.
- stdout dan stderr anak dibaca terus-menerus. Baris stderr `progress: <0..100>` menjadi persentase; tanpa baris itu progres tak tentu. UI thread tidak menunggu anak.
- Menutup jendela menyimpan isian yang masih terbuka. Menghapus penerbangan dari daftar meminta konfirmasi; labelnya memuat nama penerbangan.
- Galat pipeline dan sistem berkas tetap bahasa Inggris, di bawah judul terjemahan.
- Status ditampilkan dengan kata, bukan warna saja; semua kontrol bisa dicapai keyboard; kolom teks berlabel. Pembaca layar (NVDA/Narrator) diuji sebelum v0.1.

## Batas yang diketahui
- Folder dimasukkan lewat kolom teks atau seret-lepas; belum ada dialog folder (`rfd` bila perlu).
- Bila anak berakhir sendiri sementara cucunya masih hidup, antrean menunggu cucu itu menutup pipa (CLI membatasi tiap alat RTKLIB 10 menit).
- Dua jendela pada proyek yang sama tidak dicegah.

## Non-goals
- Penampil 3D (7c); desain visual dan dialog (langkah sesudah 7b).
- Kalibrasi per beam yang diketik (hanya lewat berkas).

## Rujukan
ADR-005, ADR-013; `docs/research/spike-gui.md`
