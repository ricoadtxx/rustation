# 2026-12-23 hapus titik outlier LiDAR

- Tujuan: awan titik bersih sejak selesai proses (tampilan 3D dan ekspor).
- Selesai: `geo::PointDensity` (sel 2 m, blok 3x3x3, maks 5 titik lain), `process --remove-outliers` (satu lintasan hitung tambahan), GUI: kotak di Pengaturan > Umum, bawaan menyala, "no" = mati.
- Keputusan (pemilik): batas titik 3D 20 juta dibatalkan, tetap 5 juta. CLI tetap opt-in. Hasil lama tanpa kunci = dibuat tanpa saringan, jadi "Proses lagi".
- Tambahan: `process --view` (maks 5 juta titik, `lasio::ViewSample`), GUI memuat `_view.las`, total dari `points_written`, pesan muat tertunda 1 s, cloud lama tetap sampai yang baru siap.
- Georeferensi paralel di `scan_pass` (std::thread::scope, maks 16 pekerja, urutan berkas). Keluaran identik byte per byte dengan c547d2f.
- Batas: hanya titik terpencil; gugusan rapat tetap; tepi sapuan jarang bisa hilang; `.hesai` dibaca sekali lagi.
- Belum: uji GUI di jendela asli; review silang.
- Langkah berikut: review silang, PR.
