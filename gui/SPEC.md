# SPEC: rustation-gui

## Tujuan
Aplikasi desktop `rustation-gui` (egui/eframe, ADR-005). Langkah 7a: pengaturan, beranda proyek, impor banyak penerbangan, pemrosesan berurutan yang bisa dilanjutkan, overlay progres, dan tampilan hasil. Penampil point cloud 3D menyusul (7c).

## API publik
Biner `rustation-gui` (tanpa argumen; build release memakai subsistem `windows`). Ia membutuhkan biner `rustation` di folder yang sama.

Pustaka (tidak bergantung pada egui):
- `text`: `Lang { Id, En }` (bawaan `Id`), `Text` dengan `get(lang)`, dan fungsi bertipe untuk teks bernilai (ADR-013). Tidak ada string UI di luar modul ini.
- `settings`: `Settings { lang, rtklib, recent }` dengan `default_path`, `load`, `save`, `remember`.
- `project`: `Project` (`create`, `open`, `save`, `add_flight`), `Flight`, `State`, `Issue`, `AddError`, `check_flight`.
- `job`: `Job` (langkah perintah dan berkas keluaran), `command`, `cli_beside_exe`, `Batch` (antrean: `new`, `tick`, `cancel`, `position`, `flight`, `progress`, `elapsed`, `is_finished`), `Spawner`, `Wake`.

## Berkas
Pengaturan: `%APPDATA%\RUSTATION\settings.yaml`; di OS lain `$XDG_CONFIG_HOME/RUSTATION/settings.yaml` atau `~/.config/RUSTATION/settings.yaml`. Kunci: `language` (`id`/`en`), `rtklib` (folder, boleh kosong; diteruskan sebagai `RUSTATION_RTKLIB`), `recent` (paling banyak 10 folder proyek). Berkas rusak: galat, bawaan dipakai, salinan disimpan sebagai `settings.bad`.

Proyek: folder berisi `rustation-project.yaml`:

```yaml
version: 1
name: <nama proyek>
output: <folder keluaran, jalur lengkap; bawaan <proyek>/output>
flights:
  - name: <unik di proyek; nama berkas keluaran>
    folder: <jalur lengkap>
    state: not_started | running | done | failed | cancelled | interrupted
    report: [<baris "kunci: nilai" dari pipeline>]
    error: [<baris galat terakhir>]
```

Berkas dibaca secara defensif: maksimal 4 MiB, kedalaman 8, tanpa alias, satu dokumen; `name` tidak boleh memuat pemisah jalur. Masukan salah menghasilkan galat bertipe yang menyebut berkas, tidak pernah panic. Penulisan lewat berkas sementara lalu rename.

## Invariant
- Logika aplikasi tidak bergantung pada egui.
- Pipeline dijalankan sebagai proses anak `rustation` (ADR-005). `gui` tidak menyalin logika pipeline dan tidak memanggil crate inti untuk memproses. Di Windows anak tidak membuka jendela konsol.
- Satu anak pada satu waktu. `running` yang ditemukan saat proyek dibuka menjadi `interrupted`. "Proses semua" melewati yang `done` dan penerbangan yang foldernya tidak memuat tepat satu `.sbg`, `.hesai`, dan `.ys` di akar.
- Anak menulis ke `_unfinished_<name>.laz`; rename ke `<name>.laz` (atau `<name>_<k>.laz` bila sudah ada) hanya setelah semua langkah sukses. Gagal atau batal menghapus berkas sementara. Berkas hasil yang sudah ada tidak pernah ditimpa.
- Batal, menutup jendela (setelah konfirmasi), atau membuang `Batch` membunuh anak dan menunggunya. Bila GUI sendiri dimatikan paksa, anak tidak ikut dibunuh; hasilnya tetap bernama `_unfinished_`.
- stdout dan stderr anak dibaca terus-menerus. Baris stderr `progress: <0..100>` menjadi persentase; tanpa baris itu progres tak tentu. UI thread tidak menunggu anak.
- Galat pipeline dan sistem berkas tetap bahasa Inggris, di bawah judul terjemahan.
- Status ditampilkan dengan kata, bukan warna saja; semua kontrol bisa dicapai keyboard; kolom teks berlabel. Pembaca layar (NVDA/Narrator) diuji sebelum v0.1.

## Batas yang diketahui
- Folder dimasukkan lewat kolom teks atau seret-lepas; belum ada dialog folder (`rfd` bila perlu).
- Membunuh anak tidak membunuh cucu prosesnya. Sebelum langkah `ppk`/`sbet` (7b) ditambahkan, perlu job object atau process group.
- Dua jendela pada proyek yang sama tidak dicegah.

## Non-goals
- Penampil 3D (7c), `sbet`, GCP, dan adjust (7b).

## Rujukan
ADR-005, ADR-013; `docs/research/spike-gui.md`
