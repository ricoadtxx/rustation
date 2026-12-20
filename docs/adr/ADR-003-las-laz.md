# ADR-003 — Library LAS/LAZ

- Status: diterima (2026-12-20)
- Tanggal: 2026-12-20
- Pengambil keputusan: pemilik

## Konteks

Keluarannya LAS 1.4 PDRF 6 (tanpa warna) dan PDRF 7 (RGB), atau LAZ (AGENTS.md §4, ROADMAP v0.1). AGENTS.md §5 mewajibkan library matang. Riset: [las-laz.md](../research/las-laz.md).

Fakta utama (dicek ulang di crates.io, 2026-12-20):
- `las` 0.11.3, MIT, aktif (rilis 2026-12-15). Mendukung LAS 1.4, format 0–10, RGB, dan extra bytes. Fitur `laz` dan `laz-parallel` tersedia.
- `laz` 0.14.0, Apache-2.0. Mendukung LAZ layered (format 6 ke atas) sejak 0.13.0, plus kompresor paralel.
- PDAL terlalu berat (C++). LAStools sebagian berbayar, sehingga dilarang oleh AGENTS.md §5.

## Opsi

1. `las` + fitur `laz-parallel`.
2. `laz` langsung dengan penulis header sendiri.
3. Binding PDAL.

## Keputusan yang diusulkan

Opsi 1: `las` dengan fitur `laz-parallel`, versi dikunci lewat `Cargo.lock`. Dipakai hanya di crate `lasio`, yang mengekspos API kecil milik RUSTATION (penulis streaming PDRF 6/7). Crate lain tidak memakai tipe `las` secara langsung.

## Konsekuensi

- Murni Rust, tanpa toolchain C.
- Ada risiko yang harus diuji sebelum v0.1 langkah 2 selesai:
  1. PDRF 6/7 dengan return extended, skala dan offset, serta VLR CRS (WKT) ditulis dengan benar;
  2. berkas terbaca di CloudStation dan alat pihak ketiga tim;
  3. keluaran LAZ byte-identik antara 1 thread dan N thread (determinisme, AGENTS.md §6);
  4. penulisan streaming 7 GB dengan memori tercatat.
- Bila salah satu gagal dan tidak bisa diperbaiki di hulu, ADR ini ditinjau ulang (opsi 2).

## Pertanyaan untuk pemilik

- Setuju menambah dependensi `las` (MIT) dan `laz` (Apache-2.0)?
- Alat pihak ketiga mana yang dipakai tim untuk membuka LAS (selain CloudStation), supaya diuji di CI bila memungkinkan?
