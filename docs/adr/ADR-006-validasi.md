# ADR-006 — Validasi terhadap CloudStation dan GCP

- Status: diterima (2026-12-20)
- Tanggal: 2026-12-20
- Pengambil keputusan: pemilik

## Konteks

Kualitas dinilai dengan angka terhadap CloudStation dan GCP, bukan dengan melihat tampilan. Tes akurasi membaca angka dari `data/MANIFEST.md` (AGENTS.md §6). Riset: [validasi.md](../research/validasi.md). Pelajaran prototipe: metrik bidang antarjalur dan perbandingan SBET terbukti berguna, tetapi dijalankan lewat skrip ad hoc dengan angka ditulis tangan ([prototipe-pelajaran.md](../research/prototipe-pelajaran.md)).

## Keputusan yang diusulkan

1. Crate `validate` menghasilkan satu laporan per penerbangan (JSON untuk test dan Markdown untuk manusia). Isinya metrik berikut:

   | Lapis | Metrik |
   |---|---|
   | Trajektori vs SBET CloudStation | bias, simpangan baku, RMS, P50, P95, maks untuk E/N/U dan roll/pitch/yaw, setelah penyelarasan waktu; dipisah jalur survei/belokan/celah GNSS |
   | Kualitas trajektori | persentase fix PPK di jalur survei, satelit yang dibuang SNR mask, celah GNSS, sigma smoother |
   | Point cloud vs CloudStation | cloud-to-cloud (rata-rata, RMS, P50, P95), dan jumlah serta kepadatan titik |
   | Antar-strip | selisih bidang-ke-bidang antarjalur (mean, std, RMSE) sebelum dan sesudah strip adjustment |
   | GCP | n, bias, RMSEz, simpangan baku, selisih per titik; n < 30 ditandai indikatif (ASPRS Edition 2) |
   | Operasional | waktu proses, memori puncak, versi biner, commit, dan parameter |

2. Angka acuan CloudStation dicatat di `data/MANIFEST.md` per penerbangan. Laporan selalu menampilkan angka RUSTATION berdampingan dengan angka acuan.
3. Ambang lulus/gagal belum ditetapkan. Ambang diputuskan pemilik setelah baseline pertama, lalu dicatat di MANIFEST (AGENTS.md §14).
4. Pemeriksa independen: PDAL (BSD) dan CloudCompare (GPL) dipakai sebagai proses terpisah untuk uji silang manual sesekali, bukan sebagai dependensi.
5. Urutan pengerjaan: perbandingan trajektori lebih dulu karena paling murah dan langsung menangkap kesalahan waktu dan sudut.

## Konsekuensi

- Exit criterion Tahap 0 #3 membutuhkan keluaran CloudStation (SBET, LAS atau `.LiData`, laporan strip, GCP) untuk sample1 dan sample2 di `data/`.
- Metrik antar-strip pada medan hutan butuh fitur selain bidang. Prototipe menemukan sample2 hampir tanpa bidang ketat.

## Pertanyaan untuk pemilik

- Bisakah CloudStation mengekspor SBET untuk sample1 dan sample2? Format apa yang tersedia (SBET biner, teks, LAS)?
- Berapa GCP yang tersedia per penerbangan, berapa akurasi surveinya, dan apa datum tingginya?
- Apakah target kelas akurasi (USGS QL atau ASPRS) diperlukan, atau angka ini cukup bersifat informatif?
