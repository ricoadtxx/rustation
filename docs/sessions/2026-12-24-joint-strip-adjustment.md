# 2026-12-24: strip adjustment lintas penerbangan

- Tujuan: penerbangan yang bertampalan dalam satu proyek disesuaikan bersama, otomatis, dengan PDF gabungan dan PDF per penerbangan.
- Selesai: `geo::solve_flights`, `connected_flights`, `flights_report`; CLI `process --ties`, `adjust`, `--before`, `adjust-report`; antrean tugas di `gui/src/job.rs`.
- Keputusan pemilik: tanpa pilihan di dialog, hanya daftar penerbangan; satu klik memproses semuanya; SBET yang ada dipakai ulang.
- Keputusan teknis: satu boresight per kalibrasi; prior tinggi jalur terhadap rata-rata penerbangannya, jadi penerbangan bergeser utuh.
- Asumsi: dua penerbangan terhubung bila berbagi minimal 30 sel (`STRIP_MIN_FLIGHT_CELLS`).
- Data asli (3 penerbangan, trajektori real-time, tanpa GCP), rerata |dz|: antar penerbangan 5,151 m menjadi 0,201 m; di dalam penerbangan 2,910 m menjadi 0,087 m. Sekitar 3,5 menit.
- Review silang: Gemini untuk solver, kuotanya habis di tengah CLI; sisanya Opus low. 5 temuan CLI dan 5 temuan GUI diperbaiki.
- Batas: lebih dari sekitar 25 penerbangan dalam satu kelompok, sebagian tidak mendapat tautan ke laporan gabungan.
- Skill: ponytail lite, caveman. Belum dicek: jendela asli, hasil dengan SBET dan GCP.
- Berikut: peringatan penerbangan yang terpisah jauh atau beda zona UTM.
