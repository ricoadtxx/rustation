# 2026-12-22 GUI: tes alur penuh setelah 8a sampai 8h

- Cara: aplikasi rilis dikendalikan lewat Windows UI Automation, data sample2.
- Alur 1: sumber SBET, 3 dari 16 jalur, strip adjustment. 16.915.869 titik, 166 detik; RMSE antar jalur 0.156 jadi 0.075 m, rerata |dz| 0.057 jadi 0.038 m.
- Alur 2: PPK + INS, 1 jalur. Fix 97,24%, semua jalur 100% fix; laporan trajektori dilihat di browser, tanpa posisi.
- Ekspor: LAS 507.477.105 byte (cocok dengan jumlah titik), LAZ ke LAZ identik per byte.
- Diperbaiki: kartu info terpotong setelah hasil baru masuk.
- PR #48 digantikan #49 (satu PR untuk 8c sampai 8h).
- Belum diuji, butuh manusia: seret tetikus, dialog berkas OS, "Buka laporan" dan "Simpan laporan", pembaca layar, GPU lemah, PC bersih, CloudStation, warna.
- Berikut: paket baru, lalu berhenti. Pemilik menaikkan versi dan membuat tag v0.1.0.
