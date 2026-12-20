# Riset: pustaka LAS/LAZ (input ADR-003)

Tanggal riset: 2026-12-20. Nomor [n] merujuk daftar Sumber. "Asumsi" berarti belum ada sumber yang dibuka.

## Ringkasan

- `las` 0.11.3 (MIT) membaca dan menulis LAS, dengan fitur opsional `laz`/`laz-parallel` yang memakai crate `laz` 0.14.0 (Apache-2.0). Keduanya aktif (rilis Desember 2026 dan November 2026).
- `laz` mendukung kompresi/dekompresi LAZ versi 4 (point format 6 ke atas, layered) sejak 0.13.0. Itu cukup untuk PDRF 6 dan 7.
- Rekomendasi: `las` dengan fitur `laz-parallel`. PDAL dan LAStools tidak dipakai (lihat Opsi).

## Temuan

| Aspek | `las` | `laz` (laz-rs) |
|---|---|---|
| Versi terbaru | 0.11.3, diperbarui 2026-12-15 [1][3] | 0.14.0, diperbarui 2026-11-15 [2] |
| Lisensi | MIT [1] | Apache-2.0 [2] |
| Repo | github.com/gadomski/las-rs [1] | github.com/tmontaigu/laz-rs [2] |
| Unduhan | 1.763.056 total, 359.172 terbaru [1] | 1.257.376 total, 607.630 terbaru [2] |
| Aktivitas | Tiga commit terbaru semua 2026-12-15 (rilis 0.11.3 dan bump dependabot) [4]; changelog: 0.11.0 2026-08-11, 0.10.0 2026-07-17 [3] | Changelog tanpa tanggal; urutan versi 0.14.0, 0.13.0, 0.10.0 [5] |

Catatan: README las-rs menyebut `laz` opsional, dan `laz-parallel` mengimplikasikan `laz` [6]. Maintainer: pemilik repo `las` gadomski, repo `laz` tmontaigu; daftar maintainer lengkap tidak saya lihat.

### LAS 1.4 dan point format

- Dokumen `las::point::Format`: "As of las 1.4, there are eleven point formats (0-10)"; `Format::new(11)` galat. Ada `is_extended` ("two bytes for its flags and scaled scan angles"), `has_color` (RGB), dan extra bytes (diperkenalkan di LAS 1.4) [7]. Dokumen modul memberi contoh `Builder::from((1, 4))` untuk LAS 1.4 [8].
- Halaman yang dibuka tidak menyebut format mana yang berwarna/extended. Dari spesifikasi LAS 1.4 yang saya ketahui (asumsi, tidak dibuka di sesi ini), PDRF 6 adalah format extended tanpa RGB dan PDRF 7 menambah RGB. Perlu diuji: tulis PDRF 6 dan 7, baca kembali, dan buka di CloudStation serta alat lain.
- Return extended (hingga 15 return, kolom classification 8 bit) dianggap ikut format extended: asumsi, uji.

### Penulisan LAZ

- `Writer::from_path` memilih kompresi dari ekstensi (`.laz` terkompres, `.las` tidak) dan butuh fitur `laz`; tanpa itu galat [8].
- `laz` 0.13.0: "compression and decompression for LAZ format version 4, used for point formats with ID 6 and above" (layered) [5]. 0.10.0 memperbaiki pelacakan perubahan untuk format 6 ke atas yang membuat berkas lebih besar dari LASzip [5]. 0.8.0 menambah dekompresi selektif layer [5]. 0.9.0 menambah `LasZipAppender` dan versi paralel untuk menambah titik [5].

### Paralelisme

- `las` 0.8.4 menambah fitur `laz-parallel` dan 0.9.9 menambah penulisan laz paralel [3]. `laz` punya `ParLasZipCompressor`/`ParLasZipDecompressor` di balik fitur `parallel` sejak 0.4.0 [5].
- Determinisme: kompresi per chunk lazimnya menghasilkan keluaran identik. Belum ada sumber yang menyatakan byte-identik antar jumlah thread. Asumsi; uji dengan hash keluaran pada 1 dan N thread (AGENTS.md §6).

### COPC

- `las` 0.9.5 (2025-04-21) menambah dukungan COPC, 0.11.0 menambah query pada berkas COPC; `CopcEntryReader` ditandai deprecated [3][8]. Penulisan COPC tidak terkonfirmasi dari sumber yang dibuka (asumsi: hanya baca). Bukan kebutuhan v0.1.

## Opsi

| Opsi | Lisensi | Catatan |
|---|---|---|
| `las` + `laz-parallel` | MIT + Apache-2.0 | Murni Rust, aktif, tanpa toolchain C. Mungkin ada celah pada atribut yang butuh VLR/EVLR khusus (CRS) yang harus diuji |
| `laz` langsung + tulis header sendiri | Apache-2.0 | Kontrol penuh, tetapi menulis ulang header/VLR/WKT. Tidak perlu di v0.1 |
| Binding PDAL | PDAL BSD (asumsi, tidak diverifikasi di sesi ini) | PDAL berbasis C++, build Windows berat, tidak ada crate Rust resmi yang saya verifikasi. Terlalu berat |
| LAStools | Lisensi campuran: sebagian open, sebagian berbayar (asumsi, tidak dibuka) | Dependensi proprietary/berbayar dilarang (AGENTS.md §5). Tidak dipakai |
| LASzip C++ | LGPL/Apache (asumsi) | `laz` sudah mengganti kebutuhan ini |

Alat pihak ketiga seperti PDAL, LAStools, dan CloudStation tetap berguna sebagai validator pembaca, bukan dependensi.

## Rekomendasi

1. Pakai crate `las` dengan fitur `laz-parallel` untuk crate `lasio`, hanya LAS 1.4, PDRF 6 (tanpa warna) dan PDRF 7 (warna) sesuai AGENTS.md §4.
2. Kunci versi (`=0.11.x` di `Cargo.lock`). Dependensi baru wajib ADR singkat dan persetujuan manusia (AGENTS.md §14).
3. Uji wajib sebelum ADR final: (i) tulis PDRF 6/7 dengan return extended, skala dan offset khusus; (ii) baca ulang di `las` dan di PDAL/CloudStation/LAStools sebagai validator; (iii) hash keluaran pada 1 thread dan N thread; (iv) baca/tulis 7 GB streaming, catat memori.
4. Uji VLR CRS (WKT) karena tidak terverifikasi di sumber.
5. COPC tunda ke setelah v0.1.

## Pertanyaan terbuka

- Apakah `las` menulis header LAS 1.4 lengkap (WKT CRS bit global encoding, jumlah titik per return 15)?
- Apakah penulisan titik streaming (tanpa memuat seluruh awan) didukung secara efisien, dan berapa memorinya?
- Apakah byte keluaran sama antar jumlah thread?
- Dukungan COPC tulis ada atau tidak.
- Lisensi PDAL/LAStools/LASzip: dikonfirmasi dari sumber resmi bila ingin dipakai sebagai alat validasi.

## Sumber

1. https://crates.io/api/v1/crates/las
2. https://crates.io/api/v1/crates/laz
3. https://raw.githubusercontent.com/gadomski/las-rs/main/CHANGELOG.md
4. https://api.github.com/repos/gadomski/las-rs/commits?per_page=3
5. https://raw.githubusercontent.com/tmontaigu/laz-rs/master/CHANGELOG.md
6. https://github.com/gadomski/las-rs (dan https://raw.githubusercontent.com/gadomski/las-rs/main/README.md)
7. https://docs.rs/las/latest/las/point/struct.Format.html
8. https://docs.rs/las/latest/las/
9. https://github.com/tmontaigu/laz-rs (lisensi Apache-2.0 tertera di halaman "About")
