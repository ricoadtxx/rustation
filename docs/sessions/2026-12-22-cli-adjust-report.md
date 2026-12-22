# 2026-12-22 — laporan strip adjustment dan `--apply-adjust` (5d)

- Tujuan: laporan yang bisa dibagikan, proses ulang tanpa menghitung koreksi lagi.
- Selesai: `<stem>_report.html` (mandiri, bisa dicetak ke PDF), `process --apply-adjust <berkas>`, stdout mencatat `calibration` dan `overrides`.
- Hasil sample1: koreksi tersimpan memberi RMSE sama (strip 0,109 m, GCP 0,047 m); 940 s lawan 1683 s.
- Keputusan: HTML, bukan PDF langsung (PDF butuh dependensi). Laporan tanpa nilai koreksi, posisi, nama berkas.
- Review: 5 temuan asal-usul berkas, semua diperbaiki (jenis masukan dan jumlah jalur di berkas koreksi, laporan lama dihapus, koreksi ditulis sebelum lintasan 2, baris `adjust:`).
- Batas: dua penerbangan atau dua berkas kalibrasi berbeda dengan jenis masukan yang sama tidak terdeteksi.
- Coding: Sonnet. Review silang: Opus low (kuota Gemini habis).
- Berikut: 6b, warna titik di `process`.
