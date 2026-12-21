# 2026-12-22 geo-trajectory

- Tujuan: v0.1 langkah 2.3, trajektori EKF real-time + interpolasi (`geo::trajectory`).
- Probe: EKF_NAV/EKF_EULER 50 Hz, pasangan 100%, mode 4 di 99,6% (1–2 hanya start-up), celah maks 20 ms.
- Keputusan pemilik: hanya mode 4; linear ECEF + slerp; celah maks 50 ms (`MAX_GAP_NS`).
- Selesai: `Trajectory`, `Sample`, `Pose`, `trajectory_from_sbg`, `TrajectoryReport`, `Rot::slerp`; 31 tes unit + 2 tes data.
- Ukur kecepatan (ΔECEF/Δt → NED vs kecepatan EKF): median 2,2 / 2,1 mm/s, p90 0,038 / 0,024 m/s (sample1 / sample2). ECEF, `R_ne`, tinggi, waktu konsisten. Ekor berat (p99 ≈ 2 m/s, maks 26 m/s): dugaan lompatan posisi EKF saat pembaruan GNSS, belum diverifikasi.
- Temuan: yaw EKF = arah gerak + 180° (median selisih 2,6° / 5,8°), satu puncak, jadi bukan galat tanda. Sumbu x IMU mengarah ke belakang terhadap arah terbang. Georeferensi tidak terpengaruh (`R_nb` adalah sikap IMU).
- Toleransi tes baru (minta persetujuan): `VELOCITY_MEDIAN_MPS` 0,01, `VELOCITY_P90_MPS` 0,1, `HEADING_MEDIAN_DEG` 20, `ATTITUDE_RAD` 1e-9.
- Review silang: tidak ada temuan tinggi/sedang; tes data diperketat (frame tak terdekode dilewati, assert sebelum indeks).
- Terbuka: arti mode 4 dari dok SBG; ekor kecepatan; satu waktu tidak naik membatalkan seluruh trajektori (cukup untuk v0.1).
- Berikut: 2.4 georeferensi + pemilihan `R_nominal` + ADR CRS.
