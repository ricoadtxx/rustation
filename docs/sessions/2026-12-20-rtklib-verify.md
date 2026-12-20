# 2026-12-20 verifikasi RTKLIB-EX (ADR-002)

- Tujuan: unduh RTKLIB-EX 2.5.1, uji convbin.
- Zip v2.5.1: SHA-256 cocok digest GitHub; berisi convbin.exe + rnx2rtkp.exe; TIDAK ada license.txt → ADR-008 diperbarui.
- Spike: opsi `--gps-raw` (08adc3b, spike/parse-sbg). Aliran diawali B5 62.
- convbin -r ubx -v 3.04 -od -os: sample1 1711 epoch, sample2 1996 epoch, 0 flag, 6 sistem dua frekuensi, SNR ada. Epoch x.39–x.40 s.
- Belum: rnx2rtkp dengan base + SNR mask (butuh koordinat base dari koordinat_base.txt, jangan dibaca ke konteks).
- Berkas kerja di scratchpad (rtklib-dl, rtklib-bin, rtk-work), tidak masuk git.
- rnx2rtkp (conf dari f9p_ppk.conf + pengaturan prototipe, gloarmode=off sementara): fix sample1 99,82/99,53% (tanpa/SNR35), sample2 90,03/97,24%.
- Konsistensi antar-varian: sample1 |dU| maks 4 cm; sample2 38 epoch |dU|>10 cm (maks 2,7 m) → ada fix salah, perlu SBET CloudStation.
- koordinat_base sample2 = tinggi orthometric → pakai header RINEX untuk sample2; MANIFEST minta tinggi ellipsoid.
