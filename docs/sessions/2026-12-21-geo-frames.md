# 2026-12-21 geo-frames

- Tujuan: v0.1 langkah 2.2, dok frame (`docs/frames.md`) + tipe frame di `geo`.
- Keputusan pemilik: konvensi prototipe (FRD, NED, Rz·Ry·Rx, h = MSL + undulation) sebagai asumsi yang dikonfirmasi data di 2.4; sumbu X Hesai ke kanan (asumsi); mounting `R_boresight · R_nominal`, `R_nominal` dipilih di 2.4.
- Selesai: `Vec3<F>`, `Rot<From, To>` (salah frame = galat kompilasi, doctest `compile_fail`), `from_rpy`, `AxisMap` (24), WGS84 geodetik ↔ ECEF, `R_ne`, `hesai_point`, modul toleransi; 21 tes + 2 doctest.
- Dependensi: `nalgebra` 0.35 (ADR-004 A), 12 crate, lisensi di daftar izin.
- Ukur: roundtrip geodetik ↔ ECEF maks 2,1e-9 m (sapuan 1,2 juta titik, h −500..20 000 m), iterasi tetap 8 langkah.
- Terbuka: konfirmasi konvensi dan `R_nominal` dengan data (2.4); gambar sumbu X di manual Hesai; ADR CRS.
- Berikut: 2.3 interpolasi trajektori EKF (EKF_NAV + EKF_EULER → pose per waktu GPST).
