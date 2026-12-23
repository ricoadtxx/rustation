# Desain aplikasi desktop

Keputusan pemilik 2026-12-22: tata letak, ukuran huruf, jarak, dan gaya tombol mengikuti prototipe Python milik pemilik (`ys2las`). Keputusan pemilik 2026-12-23: tema gelapnya hitam sungguhan dengan abu-abu netral, di semua layar (menggantikan keputusan "tidak terlalu gelap"). Tidak ada tema terang.

Dokumen ini berisi nilai desain saja. Kode prototipe tidak disalin. Semua nilai di bawah ditulis di satu modul, `gui/src/style.rs`; layar tidak menulis warna atau ukuran sendiri.

## Tata letak

```
┌────┬──────────────┬──────────────────────────────────────┐
│rel │ panel proyek │ penampil 3D                          │
│56  │ 230          │   bilah tampilan, legenda, info      │
│ikon│ penerbangan  │   mengambang di atas gambar          │
│    │ dan jalur    ├──────────────────────────────────────┤
│    │ [Proses]     │ timeline jalur (tinggi awal 150)     │
└────┴──────────────┴──────────────────────────────────────┘
```

- **Rel ikon** (lebar 56, selalu tampil): Beranda, Impor, Generate SBET (ikon satelit), Muat SBET... (ikon rute), Strip adjustment, Pewarnaan; di bawah: Ekspor LAS/LAZ, lalu Pengaturan. Tombol 40 × 40, ikon 22. Setiap ikon punya tooltip dan nama untuk pembaca layar, dan bisa dicapai dengan keyboard.
- **Beranda**: di kiri judul "Proyek" dengan jumlah proyek tersimpan; di kanan kotak cari, "Buka proyek", "Proyek baru" (utama). Di bawahnya grid kartu 280 × 132: ikon folder, nama, jumlah penerbangan, garis, waktu perubahan (UTC), folder. Seluruh kartu bisa diklik; menu di klik kanan atau tombol "...". Keadaan kosong: ikon di tengah, "Belum ada proyek", petunjuk, tombol "Proyek baru".
- **Tab beranda**: "Proyek" dan "Penerbangan lama" di bawah judul. Tab kedua: tombol folder data dan daftarnya, lalu tabel (centang, nama, waktu UTC, ukuran, SBET, LAS, proyek) dengan "Tambah ke proyek" di atasnya.
- **Ruang kerja**: panel proyek di kiri (230) berjudul "Proyek" berisi pohon yang bersih: baris proyek, lalu penerbangan dan jalurnya. Folder keluaran dan tambah lewat jalur folder adalah entri menu proyek yang membuka kartu modal. Tombol "Proses" besar di bawah panel; penampil 3D di kanan; timeline di bawahnya; bilah status tipis di dasar jendela. Selain "Proses", tombol di layar ini hanya ikon (digambar dengan garis, dengan tooltip dan nama aksesibel).
- **Penampil**: bilah tampilan di atas tengah (hanya tombol ikon 28 × 28, ikon 18: tampak atas, perspektif, paskan, grid, menu warna titik, menu ukuran titik), kartu "INFO PENERBANGAN" 300 px di kanan atas (nama penerbangan di baris pertama, ikon minus/plus; tertutup: kartu kecil berisi judul), kartu "JALUR TERPILIH" di kiri bawah, legenda warna di kanan bawah (judul kecil abu-abu huruf besar, gradien selebar kartu, nilai rendah di kiri dan tinggi di kanan). Trajektori: jalur `#a0a0a0` 1,5 px, belokan `#d8d8d8` dan transit `#808080` 1 px, aktif 3 px bergradasi `accent` ke `accent_text`, penanda waktu `#ff5c5c`, grid `#2a2a2a`, jalur yang tidak diproses `#666666`.
- **Pohon jalur**: baris 23 px berjarak 1 px, menjorok 14 px per tingkat: ikon, nama, ikon status, tombol menu (kebab, digambar hanya saat baris disorot, terpilih, atau tombol berfokus; klik kanan membuka menu yang sama). Tidak ada kotak centang dan tidak ada durasi di baris. Jalur yang diubah ditulis miring berwarna `#5eead4`. Di bawah penerbangan terpilih: baris tombol ikon (proses lagi, hasil, hasil strip adjustment, buka folder hasil) dan masalahnya dengan huruf kecil. Belokan dan transit di grup tertutup "Transit (n)".
- **Rentang jalur** (timeline): tanpa jalur aktif hanya sumbu waktu GPS dengan penanda merah dan petunjuk. Dengan jalur survei aktif: tampilan jalur dengan tepi max(20 detik, 25%), daerah rentang tembus pandang (aksen, atau `#5eead4` bila diubah) dengan gagang berpanah di kedua ujung, garis dimensi berpanah "J05 · 92.0 s", garis putus-putus di batas jalur; judul dengan waktu GPS, tombol ikon "Snap ke batas jalur" dan "Reset jalur". Tanpa trajektori: bilah segmen.
- **Strip adjustment** (dialog 560 px): judul, nama penerbangan, kotak "Pakai strip adjustment", kartu koreksi, kartu jalur ("Semua", "Tidak ada", kotak centang dalam sampai 4 kolom), kartu GCP, kartu sudut pindai, keterangan metode; di bawah "Jalankan" (utama), "Simpan", "Tutup", dengan alasan bila "Jalankan" nonaktif.
- **Hasil strip adjustment** (dialog 820 x 720): peringatan usang, kartu angka 200 px (sebelum, sesudah, persen, kata "lebih baik/lebih buruk/tetap" berwarna), tabel; tombol "Buka laporan", "Simpan laporan", "Buka folder hasil", "Tutup".
- **Wizard dan pengaturan** (dialog 1000 × 620 dan 1080 × 640, mengecil bila jendela lebih kecil; Pengaturan mengikuti jendela, 85% ukurannya, paling kecil 1080 × 640 bila muat dan paling besar 1500 × 960): navigasi halaman di kiri selebar 230, isi di kanan, tombol di kanan bawah. Wizard Generate SBET: judul "GENERATE SBET" dan nama penerbangan di tengah atas navigasi "1. Base", "2. Payload", "3. Ekspor"; judul halaman huruf besar (20 px); isian berupa grid label 160, isian 260, dan keterangan di kanannya (di bawah isian bila sisanya kurang dari 200; baris berkas base dan folder keluaran membentang sampai kolom keterangan); dropdown untuk jenis tinggi, geoid, datum, dan acuan antena; di kolom keterangan halaman Base hanya baseline dan perbandingan tinggi antena, arti isian ada di tooltip; di kaki dialog pesan galat atau peringatan base terberat (paling banyak 2 baris) di kiri, lalu "Batal", "Kembali", dan "Lanjut" atau "Proses SBET". Dialog ekspor tanpa navigasi halaman, dengan "Ekspor" di samping "Tutup". Halaman pengaturan: LiDAR, Kamera, Umum, dengan "Batal" dan "Simpan" (utama). LiDAR dan Kamera dua kolom: daftar berkas selebar 330 (paling banyak 35% isi) dengan "Pilih berkas..." di bawahnya; di kanan rincian berkas, bagian lanjutan yang tertutup untuk nilai manual, lalu nilai kalibrasi. Tiap kolom bergulir sendiri.
- **Proyek baru**: kartu modal selebar 520 di tengah beranda yang diredupkan; "Batal" dan "Buat proyek" (utama) di kanan bawah.
- **Progres**: kartu 420 di tengah, bagian belakang diredupkan dan dikunci, tombol Batal.
- Ukuran jendela awal 1400 × 850; semua layar tetap bisa dipakai pada 900 × 700.

Urutan kerja yang diikuti layar: Proyek, Impor, SBET, Proses, Strip adjustment (opsional, dengan GCP), hasil LAS/LAZ.

## Huruf

Ukuran prototipe dalam poin, dikonversi ke piksel logis pada 96 dpi.

| Pemakaian | pt | px |
|---|---|---|
| Teks biasa, tombol, isian | 9 | 12 |
| Keterangan kecil, daftar jalur | 8 | 10,7 |
| Judul kartu, judul panel | 10 | 13,3 |
| Judul bagian, tombol "Proses" | 11 | 14,7 |
| Judul dialog | 12 | 16 |
| Judul halaman | 15 | 20 |
| Judul beranda, angka utama | 18 | 24 |

Tidak ada teks di bawah 8 pt (prototipe memakai 7 pt untuk label angka; di sini dinaikkan). Pengguna bisa memperbesar seluruh tampilan (`Ctrl` + `+` / `-`).

## Jarak dan sudut

| Elemen | Nilai (px) |
|---|---|
| Rel ikon: tepi, jarak | 8 / 12, 8 |
| Panel proyek: tepi, jarak | 12, 8 |
| Beranda: tepi, jarak | 40 / 32, 16 |
| Isi dialog: tepi | 36 / 28 |
| Kartu: tepi, jarak | 14 / 12, 8 |
| Kartu progres: tepi, jarak | 24 / 20, 10 |
| Sudut: tombol dan isian / panel / kartu / kartu progres | 6 / 8 / 10 / 12 |

## Tombol

| Jenis | Gaya |
|---|---|
| Biasa | latar `raised`, garis `field_border`, tepi 10 × 5, sudut 6 |
| Utama (satu per layar) | latar `accent`, teks putih tebal, tanpa garis, tepi 18 × 6 |
| Proses | seperti utama, selebar panel, tepi 10, sudut 8, 11 pt; satu-satunya tombol berkata di ruang kerja |
| Ikon | tanpa latar; `raised` saat disorot, `selected` saat menyala; wajib tooltip dan nama |
| Berbahaya (hapus) | teks dan garis `error` |
| Tautan | tanpa latar, teks `accent_text`, bergaris bawah saat disorot |
| Rel ikon | tanpa latar; `raised` saat disorot, `selected` saat aktif |

Fokus keyboard selalu terlihat: garis 2 px `accent_text`.

## Warna

| Nama | Nilai | Pemakaian |
|---|---|---|
| `view` | `#000000` | latar penampil 3D |
| `sidebar` | `#0a0a0a` | rel ikon, navigasi dialog, kaki dialog |
| `surface` | `#121212` | latar utama, panel, dialog |
| `raised` | `#1e1e1e` | kartu, tombol, isian |
| `selected` | `#1f3557` | baris atau tombol terpilih |
| `border` | `#303030` | pemisah dan garis tepi 1 px semua lapisan mengambang (dialog, kartu, menu, tooltip, kartu beranda) |
| `field_border` | `#808080` | garis isian dan tombol |
| `text` | `#ededed` | teks utama |
| `muted` | `#a8a8a8` | keterangan |
| `accent` | `#2563eb`, disorot `#1d4ed8` | tombol utama, bilah progres |
| `accent_text` | `#8ab8ff` | tautan, fokus, halaman aktif |
| `ok` / `warn` / `error` | `#6ee7a0` / `#fbcf5a` / `#ff9d9d` | status, selalu bersama kata |

Kontras terhitung (rumus WCAG 2, diuji di `style.rs`): teks utama, keterangan, dan warna "diubah" minimal 4,5:1 di `view`, `sidebar`, `surface`, `raised`, dan `selected` (keterangan 5,18 di `selected` dan 7,01 di `raised`; teks utama 10,52 di `selected`); putih di `accent` 5,17:1; `field_border` 4,74:1 di `surface` dan 4,22:1 di `raised`. Bayangan dan latar redup dibuat lebih pekat supaya modal tetap terpisah di atas hitam.

Gradien tinggi di penampil 3D memakai peta warna publik berlisensi bebas, bukan warna dari CloudStation (AGENTS.md §15).

## Aturan

- Ikon digambar sendiri dengan garis sederhana, tanpa berkas aset dari aplikasi lain.
- Semua teks lewat `gui/src/text.rs` (ADR-013).
- Status ditulis dengan kata; warna hanya penguat.
