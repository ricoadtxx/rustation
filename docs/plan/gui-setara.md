# Rencana: GUI setara prototipe ys2las (v0.1 langkah 8)

Status (2026-12-22): langkah 8a sampai 8h selesai ditulis dan diuji di jendela asli dengan data nyata. Tersisa pemeriksaan oleh manusia (lihat `docs/sessions/2026-12-22-gui-alur-penuh.md`).

Keputusan pemilik 2026-12-22: tampilan dan fitur aplikasi desktop dibuat mirip prototipe `ys2las`. Prototipe adalah kode milik pemilik; perilakunya diikuti, kodenya tidak disalin. Warna tetap tema gelap (`docs/design/gui.md`).

## Selisih dan langkah

| Langkah | Yang ada di prototipe | Keadaan sebelum langkah 8 |
|---|---|---|
| 8a | Tombol pilih berkas dan folder di semua kolom jalur; proyek baru dari nama dan lokasi; kartu proyek dengan tanggal dan menu klik kanan; keadaan kosong | Jalur diketik atau ditempel |
| 8b | Jalur survei, belokan, dan transit dari trajektori, sebelum titik diproses; proses hanya jalur yang dipilih | Segmen baru ada setelah pemrosesan, dari titik |
| 8c | Trajektori langsung tampil di 3D saat penerbangan dibuka; pohon proyek berisi jalur; sorot dan klik jalur; panel info; grid; penanda posisi; bilah status | Penampil kosong sampai ada hasil |
| 8d | Rentang waktu tiap jalur diubah di timeline (gagang, snap, reset); jalur dijadikan transit atau sebaliknya; tersimpan di proyek | Timeline hanya menampilkan |
| 8e | Wizard trajektori: RINEX base ditemukan otomatis, cek tanda koordinat, jarak base, datum; muat SBET; laporan; ekspor ke LAS atau LAZ | Kolom isian, tanpa deteksi; tanpa muat SBET dan ekspor |
| 8f | Dialog strip adjustment: pilih jalur, GCP, hasil dengan angka sebelum dan sesudah, buka laporan, hapus koreksi | Satu kotak centang dan laporan teks |
| 8g | Pengaturan menampilkan isi kalibrasi LiDAR (per beam) dan kamera | Folder dan nilai ketikan saja |
| 8h | Tab penerbangan lama: pindai folder data, masukkan ke proyek | Tidak ada |

## Yang sengaja berbeda

- Jalur yang diproses dipilih dengan kotak centang, bukan "hanya yang rentangnya diubah": pilihannya terlihat.
- Strip adjustment dijalankan bersama pemrosesan, karena angka "sesudah" butuh lintasan kedua atas data yang sama.
- Laporan berupa HTML mandiri yang bisa dicetak ke PDF, bukan PDF langsung (tanpa dependensi penulis PDF).
- Deteksi orientasi pemasangan tidak dibuat: orientasi Qube 640 sudah terukur dan tetap di `geo`.
- Gradien tinggi tetap peta warna publik, bukan warna yang meniru CloudStation (AGENTS.md §15).

## Aturan data

Nilai kalibrasi boleh tampil di layar, tetapi tidak ditulis ke log, pesan galat, atau berkas proyek kecuali yang diketik pengguna. Nomor seri disamarkan. Koordinat base tidak tampil di panel info, bilah status, atau laporan.
