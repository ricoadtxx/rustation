# ADR-013 — Bahasa UI dan mekanisme teks

- Status: diterima (2026-12-22)
- Tanggal: 2026-12-22
- Pengambil keputusan: pemilik (dua bahasa, dipilih di pengaturan); mekanisme diputuskan di bawah mandat otonom pemilik 2026-12-22

## Konteks

AGENTS.md §4 melarang string literal tersebar sebelum bahasa UI dan mekanisme teks diputuskan. Pemilik memutuskan aplikasi desktop memakai bahasa Indonesia dan Inggris, dan pengguna memilihnya di pengaturan. CLI sudah memakai bahasa Inggris, dan sebagian keluarannya berupa pasangan `kunci: nilai` yang dibaca tes dan skrip.

## Keputusan

- **Aplikasi desktop:** Indonesia dan Inggris. Bahasa awal Indonesia. Pilihan disimpan bersama pengaturan aplikasi dan berlaku langsung, tanpa memulai ulang.
- **Mekanisme:** satu modul `gui/src/text.rs` berisi enum `Lang` dan enum `Text`. Satu fungsi `match` memetakan setiap `Text` ke pasangan teks (Indonesia, Inggris). Terjemahan yang hilang menjadi galat kompilasi, bukan teks kosong saat aplikasi berjalan.
- **Teks dengan nilai:** fungsi bertipe di modul yang sama, supaya urutan kata tiap bahasa bebas.
- **CLI:** tetap bahasa Inggris. Kunci keluaran tidak diterjemahkan.
- **Galat dari crate inti:** tetap bahasa Inggris. GUI menampilkan judul terjemahan yang menjelaskan langkah yang gagal, lalu teks galat asli sebagai rincian.
- **Angka:** titik desimal di kedua bahasa, sama dengan CLI dan berkas keluaran.

## Alternatif yang ditolak

- **`fluent` atau `rust-i18n`:** berguna untuk banyak bahasa, aturan jamak, atau penerjemah di luar tim. Untuk dua bahasa, dependensi baru tidak sepadan, dan kunci yang hilang bisa baru ketahuan saat aplikasi berjalan.
- **Berkas terjemahan (JSON/YAML) di samping biner:** berkas bisa hilang atau tidak cocok dengan versi biner.

## Konsekuensi

- Menambah bahasa ketiga berarti mengubah kode. Bila itu terjadi, pertimbangkan ulang `fluent`.
- Tidak ada string UI di luar `text.rs`, dan reviewer memeriksanya di setiap PR `gui`.
