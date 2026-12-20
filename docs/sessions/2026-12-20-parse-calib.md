# 2026-12-20 parse-calib

- Tujuan: v0.1 langkah 1.5, `rustation_parse::calib` (`.profile`, `.camera`, berkas penimpaan pengguna).
- Selesai: modul `calib` (lidar, camera, overrides), `testdata::data_file_with_ext`, target fuzz `calib_yaml`, CI fuzz 4 target × 15 s, riset `calib.md`, ADR-010, SPEC, roadmap.
- Dependensi: `yaml-rust2` 0.13 (+ arraydeque, hashlink, hashbrown, foldhash), disetujui pemilik.
- Data: profile 32 beam semua masuk akal (|boresight| < 1°, |lever| < 1 m), `selected` = per beam; kamera 1 buah 3280×2464, nilai finit. Tidak ada nilai atau nama berkas tercetak.
- Keputusan: alias YAML ditolak (bom alias), masukan ≤ 1 MiB, dokumen ganda galat. Penimpaan boleh ganti `image-size`; `camera-model-type` hanya `RadialTangential`.
- Keputusan: tipe kalibrasi tanpa `PartialEq` (tak ada float `==`); tes pakai toleransi lokal.
- Gerbang: fmt, clippy, test debug + release dengan data, `cargo check` fuzz: lulus. Fuzz belum dijalankan lokal (CI).
- Terbuka: satuan `time-offset` dan intrinsik kamera; urutan rotasi boresight (diputuskan di `geo`).
- Berikut: langkah 1.6 `rustation info` per format.
