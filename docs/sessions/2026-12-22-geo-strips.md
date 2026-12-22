# 2026-12-22 geo-strips (5b)

- Tujuan: ukur selisih tinggi antar-strip sebelum koreksi.
- Selesai: `geo::strips` (StripTally, Welford per sel-jalur, urutan deterministik), `process --strips` (return tunggal). Koding subagen Sonnet; Opus baca diff.
- Hasil sample1: pasangan 518k, mean abs 0,052, std 0,133, RMSE 0,142 m (vendor awal 0,073 / 0,059 / 0,094). Memori ~1,27 GB.
- Keputusan: ambang 1,5x vendor gagal tipis (0,142 > 0,141); itu angka sebelum koreksi, jadi tes hanya mencatat baseline; ambang dipasang di 5c pada hasil sesudah koreksi.
- Terbuka: ekor berat (jalur 2–4, 11–14); jalur 19 vs 14 vendor.
- Berikut: 5c boresight + koreksi per strip.
