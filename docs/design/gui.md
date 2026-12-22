# Desain aplikasi desktop

Keputusan pemilik 2026-12-22: tata letak, ukuran huruf, jarak, dan gaya tombol mengikuti prototipe Python milik pemilik (`ys2las`). Warnanya hanya tema gelap, dan tidak terlalu gelap. Tidak ada tema terang.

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

- **Rel ikon** (lebar 56, selalu tampil): Beranda, Impor, Trajektori, Strip adjustment, Pewarnaan; di bawah: Ekspor LAS/LAZ, lalu Pengaturan. Tombol 40 × 40, ikon 22. Setiap ikon punya tooltip dan nama untuk pembaca layar, dan bisa dicapai dengan keyboard.
- **Beranda**: di kiri judul "Proyek" dengan jumlah proyek tersimpan; di kanan kotak cari, "Buka proyek", "Proyek baru" (utama). Di bawahnya grid kartu 280 × 132: ikon folder, nama, jumlah penerbangan, garis, waktu perubahan (UTC), folder. Seluruh kartu bisa diklik; menu di klik kanan atau tombol "...". Keadaan kosong: ikon di tengah, "Belum ada proyek", petunjuk, tombol "Proyek baru".
- **Tab beranda**: "Proyek" dan "Penerbangan lama" di bawah judul. Tab kedua: tombol folder data dan daftarnya, lalu tabel (centang, nama, waktu UTC, ukuran, SBET, LAS, proyek) dengan "Tambah ke proyek" di atasnya.
- **Ruang kerja**: panel proyek di kiri berisi pohon penerbangan dan jalurnya (folder keluaran dan tempel jalur di bagian tertutup), tombol "Proses" besar di bawah panel; penampil 3D di kanan; timeline di bawahnya; bilah status tipis di dasar jendela.
- **Penampil**: bilah tampilan di atas tengah (tombol ikon 28 × 28, ikon 18, lalu combo warna dan ukuran titik), kartu info 300 px di kanan atas, kartu segmen aktif di kiri bawah, legenda warna di kanan bawah. Trajektori: jalur `#9aa3b2` 1,5 px, belokan dan transit `#5f6878` 1 px, aktif 3 px bergradasi `accent` ke `accent_text`, penanda waktu `#ff5c5c`, grid `#39404e`.
- **Pohon jalur**: baris berjarak sekitar 24 px; kotak centang, nama dan durasi, "diubah" sebagai teks, tombol "...". Di atasnya "Semua", "Tidak ada", "n dari m jalur dipilih".
- **Rentang jalur** (timeline dengan jalur survei aktif): bilah diperbesar ke jalur, gagang 8 px `accent_text` di kedua ujung, garis dimensi berpanah dengan label "J05 · 92.0 s", judul dengan waktu GPS dan "Reset jalur". Path folder proyek satu baris, dipotong di tengah, lengkap di tooltip.
- **Strip adjustment** (dialog 560 px): judul, nama penerbangan, kotak "Pakai strip adjustment", kartu koreksi, kartu jalur (kotak centang dalam sampai 4 kolom), kartu GCP, kartu sudut pindai, keterangan metode; di bawah "Jalankan" (utama), "Simpan", "Tutup", dengan alasan bila "Jalankan" nonaktif.
- **Hasil strip adjustment** (dialog 820 x 720): peringatan usang, kartu angka 200 px (sebelum, sesudah, persen, kata "lebih baik/lebih buruk/tetap" berwarna), tabel; tombol "Buka laporan", "Simpan laporan", "Buka folder hasil", "Tutup".
- **Wizard dan pengaturan** (dialog 1000 × 620 dan 1080 × 640, mengecil bila jendela lebih kecil; Pengaturan mengikuti jendela, 85% ukurannya, paling kecil 1080 × 640 bila muat dan paling besar 1500 × 960): navigasi halaman di kiri selebar 230, isi di kanan, tombol di kanan bawah. Halaman trajektori: Sumber, Base station, Payload/opsi PPK, Ringkasan, dengan "Kembali" dan "Lanjut" di kanan bawah. Dialog ekspor tanpa navigasi halaman, dengan "Ekspor" di samping "Tutup". Halaman pengaturan: LiDAR, Kamera, Umum, dengan "Batal" dan "Simpan" (utama). LiDAR dan Kamera dua kolom: daftar berkas selebar 330 (paling banyak 35% isi) dengan "Pilih berkas..." di bawahnya; di kanan rincian berkas, bagian lanjutan yang tertutup untuk nilai manual, lalu nilai kalibrasi. Tiap kolom bergulir sendiri.
- **Proyek baru**: kartu modal selebar 520 di tengah beranda yang diredupkan; "Batal" dan "Buat proyek" (utama) di kanan bawah.
- **Progres**: kartu 420 di tengah, bagian belakang diredupkan dan dikunci, tombol Batal.
- Ukuran jendela awal 1400 × 850; semua layar tetap bisa dipakai pada 900 × 700.

Urutan kerja yang diikuti layar: Proyek, Impor, Trajektori, Proses, Strip adjustment (opsional, dengan GCP), hasil LAS/LAZ.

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
| Proses | seperti utama, selebar panel, tepi 10, sudut 8, 11 pt |
| Berbahaya (hapus) | teks dan garis `error` |
| Tautan | tanpa latar, teks `accent_text`, bergaris bawah saat disorot |
| Rel ikon | tanpa latar; `raised` saat disorot, `selected` saat aktif |

Fokus keyboard selalu terlihat: garis 2 px `accent_text`.

## Warna

| Nama | Nilai | Pemakaian |
|---|---|---|
| `view` | `#1f232b` | latar penampil 3D |
| `sidebar` | `#272c36` | rel ikon, navigasi dialog, kaki dialog |
| `surface` | `#2f3541` | latar utama, panel, dialog |
| `raised` | `#3a4150` | kartu, tombol, isian |
| `selected` | `#34486b` | baris atau tombol terpilih |
| `border` | `#4a5263` | pemisah (hiasan saja) |
| `field_border` | `#7d8799` | garis isian dan tombol |
| `text` | `#e6e9ef` | teks utama |
| `muted` | `#aeb7c5` | keterangan |
| `accent` | `#2563eb`, disorot `#1d4ed8` | tombol utama, bilah progres |
| `accent_text` | `#8ab8ff` | tautan, fokus, halaman aktif |
| `ok` / `warn` / `error` | `#6ee7a0` / `#fbcf5a` / `#ff9d9d` | status, selalu bersama kata |

Kontras terhitung (rumus WCAG 2): teks utama dan keterangan minimal 4,5:1 di semua latar di atas (terendah 4,54, `muted` di `selected`); putih di `accent` 5,2:1; `field_border` di `surface` 3,4:1.

Gradien tinggi di penampil 3D memakai peta warna publik berlisensi bebas, bukan warna dari CloudStation (AGENTS.md §15).

## Aturan

- Ikon digambar sendiri dengan garis sederhana, tanpa berkas aset dari aplikasi lain.
- Semua teks lewat `gui/src/text.rs` (ADR-013).
- Status ditulis dengan kata; warna hanya penguat.
