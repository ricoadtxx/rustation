# 2026-12-22 geo-georef

- Tujuan: v0.1 langkah 2.4a, georeferensi + pemilihan `R_nominal` + cek waktu paket Hesai.
- Keputusan pemilik: 2.4 dipecah (2.4a georef, 2.4b CRS); `R_nominal` diukur sekali lalu jadi konstanta; CRS 2.4b = UTM zona otomatis, TM sendiri (Krüger orde 6), tinggi ellipsoid; branch dibuat dari PR #14 yang belum di-merge.
- Selesai: `georef.rs` (`LidarMount`, `georeference`, `Georeferencer`, `LocalNed`), `qc::spread_metric`, contoh `axis_search`, tes data `georef_data.rs`.
- Hasil: saringan fisik menyisakan 4 kandidat (6, 7, 18, 19). Kandidat 19 + UTC menang di kedua penerbangan (median sebaran 0,93 / 1,03 m vs runner-up 25 / 10,7 m). `QUBE240_AXIS_MAP = AxisMap::ALL[19]`.
- Waktu paket Hesai = UTC (GPST = UTC + 18 s); pertanyaan terbuka di `hesai.md` ditutup.
- Konvensi X kanan, FRD, NED, ZYX, tinggi ellipsoid kini berlabel "konsisten data 2.4a" (bukti gabungan).
- Penyimpangan: pemilihan paket menurut radius 150 m dari pose tengah (stride saja tidak memberi sel ≥ 10 titik).
- Toleransi baru (minta persetujuan): `QC_CELL_M` 1 m, `QC_MIN_CELL_POINTS` 10, `AXIS_MARGIN_RATIO` 0,3.
- Review silang: benar, tanpa temuan tinggi/sedang.
- Terbuka: urutan boresight dan frame lever arm (di bawah daya pisah metrik); median sebaran ~1 m (vegetasi + derau EKF).
- Berikut: 2.4b ADR CRS + UTM; PR 2.4a dibuka setelah #14 di-merge.
