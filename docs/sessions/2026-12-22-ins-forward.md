# 2026-12-22 ins-forward

- Tujuan: v0.1 langkah 4a, filter INS maju; ADR-004 B diputuskan (mandat otonom pemilik: plan dianggap disetujui).
- Selesai: crate `ins` (IMU reader, mekanisasi ECEF + J2, ES-EKF 15 state loosely coupled, update posisi `.pos` dengan lever arm `.ys`, rekaman untuk RTS, P0), `PosEpoch::sd_cross_m`.
- Laporan vendor dibaca atas izin pemilik: SBET (Qinertia 5.1, tightly coupled, tanpa RTS) dan strip adjustment (14 strip, 1 GCP terpakai). Angka di `data/MANIFEST.md`; serial, lisensi, koordinat tidak disalin.
- Temuan: base sample1 resmi = `koordinat_base.txt` (marker, tinggi ellipsoid); header `APPROX POSITION` meleset 2,18 m. Base sample2 resmi = `koordinat_base.txt` dengan tinggi orthometrik; tes memakai undulasi EKF_NAV `.sbg`. Model = Qube 640 (PR #21). Tinggi antena base (PR #22).
- Hasil: NIS rata-rata 0,86 / 1,16; tolak 0% / 0,5%; outage 10 s p95 0,55 / 0,73 m; sudut frame IMU median 0,96° / 1,26°; selisih vs EKF SBG (real-time) vertikal median 1,6 / 3,5 m, roll/pitch ~0,05–0,07°.
- Review silang: Opus low (kuota Gemini 0%). Diperbaiki: kovarian `.pos` (sign·sqrt), pemulihan gate, S non-PD = tolak, statistik NIS, ambang tes.
- Terbuka: NIS ~1 bukan 3 (derau getaran, tanpa coning/sculling); yaw p95 4,2° vs EKF SBG di sample1; frame lever arm masih asumsi sampai 4d/GCP; tes CLI `ppk` sample2 masih memakai header (perbaiki + `--geoid-n sbg`).
- Berikut: PR `ppk` sample2 base resmi, 4b smoother RTS, 4c SBET.
