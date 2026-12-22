# 2026-12-22 GUI: pengaturan pilih berkas, kartu proyek baru

- Tujuan: revisi pemilik. Pengaturan harus mirip ys2las, kalibrasi pilih berkas bukan folder, "Proyek baru" jadi kartu mengambang.
- Selesai: Pengaturan = LiDAR, Kamera, Umum. Daftar berkas kiri, rincian kanan, "Batal"/"Simpan". "Pengaturan untuk" dan halaman Kalibrasi hilang. Nilai manual di bagian lanjutan yang tertutup.
- Selesai: kartu modal 520 px untuk proyek baru. CLI `--calib` dan `--camera-calib` terima berkas atau folder, hasil identik byte.
- Keputusan: tanpa pilihan tersimpan, tiap penerbangan pakai berkasnya sendiri. Halaman "Pemasangan" ys2las tidak dibuat: deteksi orientasi belum ada.
- Review silang: Gemini habis kuota, fallback Opus low. 5 temuan, semua diperbaiki (seret folder saat Pengaturan terbuka, tutup jendela saat gagal simpan, klik baris terpilih, bagian lanjutan tertutup, nomor seri di Pewarnaan).
- Belum diuji: dialog berkas OS (oleh pemilik).
- Berikut: pemilik coba aplikasi. v0.2 belum dimulai.
