# 2026-12-22 — kamera: waktu foto, pose, proyeksi (6a)

- Tujuan: crate `camera` dasar, ukur latensi dan konvensi sebelum pewarnaan.
- Selesai: `photo_times`, `CameraMount`, `CameraModel`, `Image` (zune-jpeg, ADR-012), `sbg_event_times`, `AxisMap::to_rot_from`. Alat ukur `examples/latency_search.rs`.
- Hasil: dua penerbangan setuju. Latensi 0,23 sampai 0,26 s, default 0,25. Axis map `ALL[8]`. Sudut kecil dipakai, tanda dibalik. `px`/`py` absolut.
- Keputusan: beda dari prototipe (0,42 s, sudut diabaikan); skor optimum itu lebih rendah di kedua penerbangan.
- Ragu: pitch dan latensi hampir degenerate; tanda terbalik terukur, belum dijelaskan; satu unit kamera saja.
- Sensor: angka yang bisa dipakai menghitung nilai kalibrasi dihapus dari dokumen riset. Versi lama masih ada di riwayat git.
- Coding: Sonnet. Review silang: Opus low (kuota Gemini habis).
- Berikut: 6b, `process` mewarnai titik (setelah 5d merge). Urutkan foto secara numerik (di kedua penerbangan sama dengan urutan leksikal).
