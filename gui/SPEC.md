# SPEC: rustation-gui

## Tujuan
Aplikasi desktop `rustation-gui` (egui/eframe, ADR-005). Langkah 7a: pengaturan, beranda proyek, impor banyak penerbangan, pemrosesan berurutan yang bisa dilanjutkan, overlay progres, dan tampilan hasil. Langkah 7c (bagian pertama): tema gelap dan penampil point cloud 3D sebagai modul pustaka; pemasangannya ke layar aplikasi menyusul.

## API publik
Biner `rustation-gui` (tanpa argumen; build release memakai subsistem `windows`). Ia membutuhkan biner `rustation` di folder yang sama.

Modul yang bergantung pada egui:
- `style`: semua warna, ukuran huruf, jarak, dan sudut desain sebagai konstanta; `apply(ctx)` (hanya tema gelap); `primary_button`, `process_button`, `danger_button`, `rail_button` (`Icon`, nama wajib untuk tooltip dan pembaca layar), dan `card`.
- `viewer`: `Viewer` (`new(render_state)`, `load(ctx, path)`, `clear`, `set_max_points`, `ui(ui, lang)`), `ColorMode`, `DEFAULT_MAX_POINTS` (5 juta), `MAX_POINTS_LIMIT` (20 juta).

Pustaka (tidak bergantung pada egui):
- `text`: `Lang { Id, En }` (bawaan `Id`), `Text` dengan `get(lang)`, dan fungsi bertipe untuk teks bernilai (ADR-013). Tidak ada string UI di luar modul ini.
- `settings`: `Settings { lang, rtklib, recent }` dengan `default_path`, `load`, `save`, `remember`.
- `project`: `Project` (`create`, `open`, `save`, `add_flight`), `Flight`, `State`, `Issue`, `AddError`, `check_flight`.
- `job`: `Job` (langkah perintah dan berkas keluaran), `command`, `cli_beside_exe`, `Batch` (antrean: `new`, `tick`, `cancel`, `position`, `flight`, `progress`, `elapsed`, `is_finished`), `Spawner`, `Wake`.

## Penampil 3D
- Jendela harus memakai renderer wgpu dengan `NativeOptions::depth_buffer = 32`.
- Berkas dibaca lewat `rustation_lasio::read_cloud` di thread latar; buffer GPU (paling banyak 2 juta titik per buffer, 20 byte per titik) juga dibuat di thread itu. Muatan baru, `clear`, atau membuang `Viewer` membatalkan yang sedang berjalan. Pipeline dibuat sekali; muatan baru hanya mengganti buffer, dan buffer lama dibuang saat muatan dimulai. Thread yang panic tetap membangunkan UI, yang menampilkan pesan bahwa pemuatan berhenti.
- Mode warna diganti lewat uniform tanpa mengunggah ulang: tinggi (viridis, CC0), intensitas (abu-abu), jalur terbang dan nomor return (Okabe-Ito, abu-abu menggantikan hitam, berulang tiap 8), RGB (hanya bila berkas berwarna; bawaan bila ada, selain itu tinggi). Rentang tinggi dan intensitas memakai persentil 1 sampai 99 dari titik yang dimuat. Bila kanal warna terbesar dari titik yang dimuat paling besar 255, berkas dianggap menyimpan warna 8 bit dan byte bawah yang dipakai; selain itu byte atas. Legenda dibatasi pada ruang di bawah bilah tampilan dan bisa digulir.
- Titik berupa quad 2 piksel logis (bawaan), atau titik 1 piksel fisik.
- Navigasi: seret kiri memutar, seret kanan atau tengah menggeser, roda memperbesar; tombol tampak atas (utara di atas, timur di kanan), perspektif, dan paskan. Bila penampil berfokus: panah memutar, Shift+panah menggeser, `+`/`-` memperbesar. Klik ganda untuk memilih pusat putar belum ada.
- Koordinat kamera `f64` relatif terhadap origin cloud sampai matriks akhir.
- Contoh: `cargo run -p rustation-gui --example viewer -- [berkas.las|.laz]`; tanpa argumen membuat cloud sintetis di folder sementara.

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
- LOD, octree, picking, pengukuran, dan penanganan perangkat GPU hilang. `sbet`, GCP, dan adjust (7b).

## Rujukan
ADR-005, ADR-013; `docs/research/spike-gui.md`
