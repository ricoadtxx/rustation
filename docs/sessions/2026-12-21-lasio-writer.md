# 2026-12-21 lasio-writer

- Tujuan: v0.1 langkah 2.1, crate `lasio` (LAS 1.4 PDRF 6/7 + LAZ, streaming).
- Keputusan pemilik: langkah 2 dipecah 2.1–2.6; Adjusted Standard GPS Time; skala 0,001 m; alat pihak ketiga Global Mapper (cek manual).
- Selesai: `Writer`/`Point`/`Options`/`Summary`/`LasioError`, 14 tes integrasi (cek header mentah tanpa `las`, roundtrip, proptest, determinisme LAZ 1 vs 4 thread), contoh `stress` dan `sample`, SPEC, ADR-003 "Hasil uji", roadmap.
- Dependensi: `las` 0.11.3 (+laz 0.14, rayon, chrono, uuid, thiserror, dll.), `rayon` dev; lisensi semua di daftar izin.
- Koreksi atas `las`: hitungan legacy diisi nol (LAS 1.4 PDRF 6+); sudut pindai dibulatkan, bukan dipotong.
- Ukur: 50 juta titik LAZ 51,7 s, puncak memori 6,3 MB. `write_point` satu thread (~1 juta titik/s).
- Review silang: writer kini tertandai rusak setelah galat `las` (hitungan header bisa memuat titik hilang).
- Terbuka: cek berkas `--example sample` di Global Mapper dan CloudStation (pemilik). Kompresi paralel per batch bila kecepatan jadi hambatan.
- Berikut: 2.2 dok frame + tipe `geo` (butuh keputusan konvensi dan arah sumbu X Hesai dari manual).
