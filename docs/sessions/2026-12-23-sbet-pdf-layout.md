# 2026-12-23: tata letak laporan PDF SBET

- Tujuan: laporan SBET terlihat mirip laporan YellowScan (permintaan pemilik), dengan warna, kalimat, dan gambar milik sendiri.
- Selesai: pie chart jenis solusi, tabel berpita dua kolom, label status, gambar lintasan relatif, grafik per topik (sikap, kecepatan, posisi, lintasan, kualitas INS).
- Aturan label status ada di `cli/SPEC.md`; tidak ada label yang menilai akurasi.
- Koordinat base tetap hanya di bagian Base station. Lintasan dan tinggi relatif terhadap titik awal, tanpa foto satelit.
- SBET dan keluaran layar tidak berubah.
- Review silang: Opus effort low (kuota Gemini 0%), 4 temuan, semua diperbaiki (sumbu x IMU menghadap belakang, base RINEX 2, klaim lokasi, nama BM panjang).
- Berikut: halaman per satelit (branch `feat/gnss-satellite-qc`), lalu laporan strip adjustment sebagai PDF (branch `feat/cli-strip-pdf`).
