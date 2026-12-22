# ADR-014 — Pembaca TIFF untuk ortomosaik GeoTIFF

- Status: diterima 2026-12-22, mandat otonom pemilik
- Tanggal: 2026-12-22
- Pengambil keputusan: pemilik (mandat otonom)

## Konteks

Warna titik boleh diambil dari ortomosaik GeoTIFF (v0.1 langkah 6c). Ortomosaik umum memakai strip atau tile, kompresi Deflate, LZW, atau JPEG, dan bisa berupa BigTIFF. AGENTS.md §5: format gambar tidak ditulis sendiri, dan dependensi baru butuh ADR singkat.

## Keputusan

`tiff` 0.11 (image-rs) dengan `default-features = false`, fitur `deflate`, `jpeg`, dan `lzw`, dipakai di `camera` (dan di `cli` hanya untuk menulis berkas uji). Tag GeoTIFF dibaca lewat pembaca tag crate itu; aturan georeferensi ditulis sendiri di `camera/src/ortho.rs`.

| | |
|---|---|
| Versi terkunci | `tiff` 0.11.3 |
| Lisensi | MIT, diizinkan `deny.toml` |
| Dependensi transitif (`cargo tree`) | `flate2` (dengan `crc32fast`, `miniz_oxide`, `adler2`, `simd-adler32`, `cfg-if`), `half` (dengan `num-traits`, `libm`, `zerocopy`), `quick-error`, `weezl`, `zune-jpeg` (dengan `zune-core`) |
| Lisensi transitif (Cargo metadata) | `flate2`, `crc32fast`, `half`, `weezl`, `cfg-if`: MIT OR Apache-2.0; `miniz_oxide`: MIT OR Zlib OR Apache-2.0; `adler2`: 0BSD OR MIT OR Apache-2.0; `simd-adler32`: MIT; `quick-error`: MIT/Apache-2.0; `zune-*`: MIT OR Apache-2.0 OR Zlib; `zerocopy`: BSD-2-Clause OR Apache-2.0 OR MIT |
| Crate baru di `Cargo.lock` | tidak ada: `tiff` sudah terkunci lewat `eframe` dan `arboard` (GUI) |
| Ukuran sumber | `tiff` 471 KiB (folder crate) |
| Aktivitas | crates.io: diperbarui 2026-02-10 |

## Alternatif yang ditolak

- Parser TIFF sendiri: strip, tile, BigTIFF, tiga kompresi, dan predictor adalah banyak kode pada data tak tepercaya; bertentangan dengan AGENTS.md §5.
- Binding `gdal` 0.19 (MIT): membungkus pustaka C GDAL yang harus dipasang dan didistribusikan bersama aplikasi Windows. GDAL akan memberi pembacaan per jendela dan reprojeksi, yang belum dibutuhkan.
- `geotiff` 0.1.0 (MIT): versi awal; tidak dievaluasi lebih jauh.

## Konsekuensi

Keterbatasan `tiff` 0.11.3 yang ditemukan di sumbernya dan cara menanganinya:

- Kompresi JPEG mengembalikan komponen tanpa konversi warna; YCbCr dikonversi ke RGB di `camera`.
- `strip_count` gagal pada `RowsPerStrip = 2^32 - 1`; jumlah potongan dihitung sendiri.
- Predictor dengan sampel tambahan yang dibuang memakai langkah yang salah; kombinasi itu ditolak.
- Berkas rusak dapat mencapai `assert!` atau `unwrap`; pembacaan dibungkus `catch_unwind`.
