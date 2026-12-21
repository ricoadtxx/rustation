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

## Hasil uji (v0.1 langkah 2.1, 2026-12-21)

Implementasi: crate `lasio` ([SPEC](../../lasio/SPEC.md)), tes di `lasio/tests/lasio.rs`.

1. **PDRF 6/7, return extended, skala/offset, WKT: lulus.** `las` 0.11.3 menulis LAS 1.4 dengan header 375 byte, hitungan titik u64 dan 15 hitungan per return, skala/offset, serta VLR `LASF_Projection` 2112. Tes membaca byte mentah tanpa `las` (offset LAS 1.4 R15) dan membandingkannya, lalu membaca ulang dengan `las` (proptest, koordinat dalam 0,5 mm, waktu, return, intensitas, sumber, RGB, sudut pindai sama persis). Dua hal yang `las` tidak lakukan sendiri dan ditangani `lasio`: (a) hitungan titik legacy 32 bit diisi `las` padahal LAS 1.4 mewajibkan nol untuk PDRF 6 ke atas, jadi `finish` menimpanya dengan nol; (b) `las` memotong (bukan membulatkan) sudut pindai `f32` ke `i16`, jadi `lasio` memberi `f32` yang jatuh tepat pada satuan 0,006° (diuji untuk seluruh `i16`). Bit WKT (bit 4) dan bit waktu standar (bit 0) dari global encoding terisi benar.
2. **Terbaca di CloudStation dan alat pihak ketiga: menunggu pemilik.** Alat pihak ketiga tim adalah Global Mapper (dicek manual, bukan di CI). Berkas contoh: `cargo run -p rustation-lasio --example sample -- <folder>` menulis `sample6.las`, `sample6.laz`, `sample7.las` (WGS 84 / UTM 48S). Cek CloudStation menunggu LAS dari pemilik.
3. **LAZ byte-identik antar thread: lulus.** 300 ribu titik ditulis di pool rayon 1 thread dan 4 thread, serta dua kali di 1 thread: ketiga berkas identik. Catatan: jalur `Writer::write` di `lasio` memasukkan satu titik per panggilan, dan `laz::ParLasZipCompressor` memampatkan tiap chunk (50000 titik) di thread pemanggil, jadi tidak memakai rayon sama sekali. Jalur paralel hanya aktif lewat `las::Writer::write_points` (blok titik); tes terpisah memeriksa jalur itu (300 ribu titik, 1 vs 4 thread) dan hasilnya juga identik.
4. **Streaming dan memori: lulus.** `cargo run --release -p rustation-lasio --example stress -- 50000000 <out.laz>`: 50 juta titik LAZ dalam 51,7 s, puncak working set 6,3 MB, tidak tumbuh dengan jumlah titik (rincian di `docs/research/las-laz.md`).

Dependensi: `las` (fitur `laz-parallel`) hanya ditarik oleh `lasio`. `laz` ikut sebagai dependensi `las`. `rayon` 1.12 (versi yang sama dengan yang ditarik `laz`) ditambahkan sebagai dev-dependency `lasio` untuk menjalankan tes determinisme di pool 1 dan 4 thread; tidak masuk biner. `cargo tree -p rustation-lasio -e normal` berisi 24 entri (termasuk `rustation-lasio` dan `rustation-time`); semua berlisensi MIT, Apache-2.0, (MIT OR Apache-2.0), Unlicense OR MIT, atau (MIT OR Apache-2.0) AND Unicode-3.0, dan semuanya ada di daftar izin `deny.toml`. Tambahan di `Cargo.toml` workspace: `[profile.dev.package.laz] opt-level = 3` agar tes LAZ di build debug tidak lambat.
