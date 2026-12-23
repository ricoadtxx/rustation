# 2026-12-23 PPK `rejionno` 2 ke 5

- Tujuan: cari sebab fix RUSTATION 99,53% vs ys2las 100% di sample1.
- Uji: ganti pengaturan satu per satu ke nilai ys2las. `rejionno` 5 sendiri sudah cukup untuk 100%.
- sample1: fix 99,53 ke 100%, mean NIS 0,86 ke 0,82, separasi vertikal 1,72 ke 1,48 cm.
- sample2: fix 97,24 ke 100%, update ditolak 15 ke 8, dipaksa 2 ke 1, separasi H 5,3 ke 3,5 cm, V 3,3 ke 2,2 cm.
- sample2: 83 epoch fix di keduanya tapi beda > 5 cm. Terhadap INS masing-masing: rms 7,0 cm (nilai 2) vs 2,4 cm (nilai 5). Beda horizontal terbesar 22 cm. Nilai 2 kemungkinan salah fix.
- sample1 vs SBET CloudStation (selisih tetap badan dikeluarkan): 3D p95 5,51 ke 5,40 cm, rms bawah 0,87 ke 0,82 cm; sikap praktis sama.
- Keputusan: pemilik setuju `rejionno` 5. `armode` tetap continuous (fix-and-hold sendiri menurunkan fix).
- Belum: median satelit ys2las 14 vs 21 belum dijelaskan. Tidak ada acuan luar di sample2.
- Berikut: PR laporan PDF, lalu keputusan pemilik soal state lever arm dan faktor skala INS.
