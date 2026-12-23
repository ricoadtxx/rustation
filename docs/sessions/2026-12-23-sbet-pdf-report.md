# 2026-12-23: laporan SBET dalam PDF

- Tujuan: laporan `sbet` langsung tersimpan sebagai PDF, urutan bagian seperti laporan SBET YellowScan.
- Selesai: `cli/src/pdf.rs` (penulis PDF 1.4 kecil, tanpa dependensi baru), `sbet_report.rs` ditulis ulang, `--base-name`, GUI mengirim nama BM dan membuka PDF.
- Isi: sampul, data impor, pengaturan, datum, base, status IMU, solusi, grafik, berkas keluaran. Susunan dan kalimat milik sendiri (clean-room).
- Keputusan pemilik: koordinat base ditulis di bagian Base station saja. `*_sbet_report.pdf` masuk `.gitignore`; jangan dibagikan sembarangan.
- Laporan HTML lama dihapus saat SBET dibuat ulang; GUI masih membuka HTML bila PDF belum ada.
- Hasil: SBET identik byte demi byte dengan acuan; tambahan waktu sekitar 1,5 detik; PDF sekitar 1,2 MB.
- Tidak ada (YellowScan punya): halaman QC per satelit, ionosfer, delta angle, rincian perangkat keras, gravitasi rata-rata.
- Review silang: Opus effort low (kuota Gemini 0%), 5 temuan, semua diperbaiki (label SNR mask, laporan lama yang terkunci, tiga label).
- Berikut: pemilik mencoba PDF; v0.2 tidak dimulai.
