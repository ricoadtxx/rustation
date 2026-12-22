# ADR-012 — Dekoder JPEG untuk foto udara

- Status: diterima 2026-12-22, mandat otonom pemilik
- Tanggal: 2026-12-22
- Pengambil keputusan: pemilik (mandat otonom)

## Konteks

Foto kamera bawaan Qube 640 adalah JPEG baseline 3280 × 2464. Pewarnaan titik (v0.1 langkah 6) butuh piksel RGB di memori. AGENTS.md §5: format gambar tidak ditulis sendiri, dan dependensi baru butuh ADR singkat.

## Keputusan

`zune-jpeg` 0.5 dengan `default-features = false`, fitur `std` dan `x86` (SIMD), dipakai hanya di `camera`. `zune-core` 0.5 ikut sebagai dependensi langsung karena opsi dekoder dan `ZCursor` ada di sana.

| | |
|---|---|
| Versi terkunci | `zune-jpeg` 0.5.17, `zune-core` 0.5.5 |
| Lisensi | MIT OR Apache-2.0 OR Zlib (keduanya), diizinkan `deny.toml` |
| Dependensi transitif | hanya `zune-core` (`cargo tree`) |
| Ukuran sumber | `zune-jpeg` 1,2 MB, `zune-core` 193 KB (folder crate) |
| Aktivitas | crates.io: diperbarui 2026-12-16 dan 2026-12-15 |

Dekoder dibatasi: sisi maksimum 16384 piksel, mode ketat, keluaran RGB. Galat dekode menjadi `CameraError::Jpeg`.

## Alternatif yang ditolak

- `jpeg-decoder` 0.3.2 (MIT OR Apache-2.0): diperbarui terakhir 2025-06-21 di crates.io; fitur bawaannya menarik `rayon`.
- `image` 0.25 (MIT OR Apache-2.0): pustaka banyak format; yang dibutuhkan hanya dekode JPEG.
- Binding C (libjpeg-turbo): menambah toolchain C dan `unsafe` FFI di build Windows.

## Konsekuensi

- `zune-jpeg` memakai `unsafe` untuk jalur SIMD. Berkas masukan berasal dari kamera pengguna sendiri.
- Kecepatan dekode belum dibandingkan antar-pustaka (tidak diukur).
