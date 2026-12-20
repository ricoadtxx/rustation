# Riset: validasi pipeline LiDAR terhadap produk acuan dan GCP

Tanggal riset: 2026-12-20. Untuk ADR-006. Semua ambang adalah TBD sampai baseline pertama terukur.

## Ringkasan

- Validasi RUSTATION punya empat lapis: (1) trajektori vs CloudStation, (2) point cloud vs CloudStation, (3) konsistensi internal antar-strip (swath), (4) akurasi absolut terhadap GCP/checkpoint.
- Standar rujukan: ASPRS Positional Accuracy Standards Edition 2 (2023, Versi 2 dari 2024) dan USGS Lidar Base Specification (2025 rev. A). Angka USGS di bawah dibaca dari tabel resmi; angka ASPRS banyak yang tidak terverifikasi langsung dari dokumen utamanya.
- Perubahan ASPRS Edition 2 yang relevan: batas 95% confidence dihapus (hanya RMSE), minimal checkpoint 20 menjadi 30 (maksimum 120), NVA tetap lulus/gagal, VVA hanya dilaporkan, kesalahan survei checkpoint masuk ke perhitungan.
- Alat terbuka: PDAL (BSD) dan CloudCompare (GPL, termasuk C2C dan plugin M3C2). Kita menulis pembanding sendiri di crate `validate`, dan memakai alat itu sebagai pemeriksa independen.
- Usulan: rekam satu set metrik tetap per penerbangan (bagian Usulan). Tidak ada ambang yang diklaim; semuanya TBD.

## Temuan

### 1. Standar akurasi ASPRS Edition 2 vs 2014
Sumber: [USGS: adopsi standar akurasi](https://www.usgs.gov/ngp-standards-and-specifications/adopt-updated-accuracy-standards), [LIDAR Magazine, Okt 2023](https://lidarmag.com/2023/10/06/the-asprs-positional-accuracy-standards-edition-2/), hasil pencarian tentang [pengumuman ASPRS Versi 2](https://old.asprs.org/?p=28259) (halaman ini tidak saya buka).

| Aspek | 2014 (Edition 1) | Edition 2 |
|---|---|---|
| Ukuran akurasi | RMSE dan batas 95% confidence | hanya RMSE; 95% confidence dihapus |
| Minimal checkpoint | 20 | 30 |
| Maksimal checkpoint | tidak ada batas | 120 untuk proyek besar |
| Akurasi survei kontrol/checkpoint | kontrol 4x lebih baik, checkpoint 3x lebih baik dari produk | 2x lebih baik dari target produk; kesalahan survei checkpoint dimasukkan ke akurasi produk |
| NVA | lulus/gagal | tetap lulus/gagal |
| VVA | lulus/gagal | dilaporkan saja; uji butuh minimal 30 titik, evaluasi per selisih, bukan RMSE |
| Istilah baru | - | akurasi posisi 3D (RMSE3D, gabungan horizontal dan vertikal) |
| Akurasi relatif swath-ke-swath | - | disebut sebagai ukuran tambahan; detail tidak ada di artikel yang dibaca |

Catatan: sumber USGS dan LIDAR Magazine konsisten soal NVA/VVA dan 20 menjadi 30. Rumus RMSEz, kelas akurasi, dan angka ambang Edition 2 tidak terbaca (rumus berupa gambar di artikel; dokumen utama tidak saya buka). Versi: Edition 2 Versi 1.0 disetujui Agustus 2023; Versi 2 (2024) menambah empat addenda termasuk satu untuk pemetaan dengan LiDAR (hasil pencarian, halaman ASPRS tidak dibuka).

### 2. USGS Lidar Base Specification
Sumber: [Tabel LBS](https://www.usgs.gov/ngp-standards-and-specifications/lidar-base-specification-tables), [adopsi akurasi](https://www.usgs.gov/ngp-standards-and-specifications/adopt-updated-accuracy-standards). Versi terbaru menurut hasil pencarian: 2025 rev. A (10 Juni 2025); halaman revisi tidak saya buka.

Akurasi relatif vertikal data swath (RMSDv, meter):

| Kelas | Presisi permukaan halus | Selisih tumpang-tindih swath |
|---|---|---|
| QL0 | maks 0,03 | maks 0,04 |
| QL1 | maks 0,06 | maks 0,08 |
| QL2 | maks 0,06 | maks 0,08 |
| QL3 | maks 0,12 | maks 0,16 |

Akurasi absolut permukaan non-vegetasi (RMSEv): QL0 maks 0,050 m; QL1 dan QL2 maks 0,100 m; QL3 maks 0,200 m. Kepadatan pulsa: QL1 minimal 8,0 pls/m² (jarak maks 0,35 m), QL2 minimal 2,0 pls/m². Halaman tabel tidak mendefinisikan RMSDv dan tidak menjelaskan cara pengukuran; teks lengkap spesifikasi (rumus, syarat area uji, batas selisih maksimum) belum dibaca. Kelas-kelas tersebut dirancang untuk survei yang luas, bukan otomatis untuk misi UAV kecil; pemakaian sebagai sasaran RUSTATION adalah pilihan kita (asumsi).

Di USGS: VVA tidak lagi syarat; NVA (RMSEv) kini harus memasukkan kesalahan survei.

### 3. Perbandingan trajektori
Tidak ada sumber yang dibaca untuk bagian ini; isi berikut adalah usulan teknik (asumsi dari praktik umum, bukan kutipan).
- Selaraskan waktu dulu (GPST sama; periksa offset konstan dengan korelasi silang kecepatan/yaw rate), lalu interpolasi satu trajektori ke epok yang lain.
- Bandingkan posisi dalam ENU lokal (E, N, U) dan sikap (roll, pitch, yaw, dengan penanganan wrap yaw) per epok.
- Statistik: rata-rata (bias), simpangan baku, RMS, persentil 50/95/maks, per sumbu; plot terhadap waktu; pisahkan segmen lurus vs belokan dan celah GNSS.
- Syarat: kedua trajektori harus pada datum, epok referensi, dan titik acuan yang sama (IMU vs antena vs LiDAR); jika tidak, selisih konstan palsu muncul.

### 4. Perbandingan point cloud
- Cloud-to-cloud (C2C): jarak titik terdekat per titik ke cloud referensi. CloudCompare mencatat bahwa tetangga terdekat jarang berupa titik terdekat di permukaan, terutama bila referensi jarang atau berlubang; tersedia model lokal (bidang kuadrat terkecil, triangulasi 2.5D, kuadrik) dan referensi sebaiknya cloud yang lebih padat. Titik di luar "Max dist." diberi nilai ambang. Sumber: [wiki CloudCompare C2C](https://www.cloudcompare.org/doc/wiki/index.php/Cloud-to-Cloud_Distance).
- M3C2: jarak sepanjang normal lokal, dengan estimasi ketidakpastian; parameter: skala normal, skala proyeksi, kedalaman maksimum, galat registrasi. Hasil: jarak bertanda dan signifikansi perubahan. Sumber: [Lague dkk. 2013](https://arxiv.org/abs/1302.1183) (ringkasan hasil pencarian) dan [wiki plugin M3C2](https://www.cloudcompare.org/doc/wiki/index.php/M3C2_(plugin)).
- Selisih antar-swath dan permukaan halus (USGS): ukur selisih vertikal di area tumpang-tindih antar strip dan simpangan di permukaan datar (atap, jalan, lapangan). Tabel USGS di atas memberi nama metriknya; prosedur rinci di teks spesifikasi belum dibaca.
- Perbandingan dengan CloudStation: karena tidak ada kebenaran dasar sempurna, selisih terhadap CloudStation adalah ukuran paritas, bukan akurasi. Akurasi dinilai dengan GCP.
- Gunakan DEM/grid selisih (raster) sebagai tampilan tambahan, bukan satu-satunya angka (asumsi).

### 5. Akurasi vertikal terhadap GCP
- Selisih Z = Z cloud (interpolasi dari titik tanah di sekitar checkpoint) minus Z checkpoint. RMSEz = akar dari rata-rata kuadrat selisih; RMSE adalah ukuran utama di Edition 2 (sumber: LIDAR Magazine di atas). Rumus ini bentuk standar; teks ASPRS tidak saya buka.
- NVA: checkpoint di permukaan terbuka non-vegetasi; harus memenuhi ambang kelas. VVA: checkpoint di bawah vegetasi; dilaporkan (selisih per titik, tanpa RMSE sebagai kriteria). Minimal 30 checkpoint untuk klaim formal; di bawah itu laporkan sebagai indikatif (asumsi: jumlah GCP proyek kecil mungkin kurang dari 30).
- Edition 2: sertakan galat survei checkpoint dalam hasil. Akurasi survei checkpoint minimal 2x lebih baik dari target produk.
- Hutan: relevan, karena lokasi uji RUSTATION mencakup hutan; VVA melaporkan efek tajuk dan klasifikasi tanah, bukan hanya georeferensi.
- Horizontal: GCP hanya berguna bila fitur terlihat di cloud (mis. tanda target, sudut atap); metodenya tidak ada di sumber yang dibaca (asumsi).

### 6. Alat terbuka
| Alat | Lisensi | Fungsi relevan | Sumber |
|---|---|---|---|
| PDAL | BSD | `pdal info`, `translate`, `pipeline`; baca/tulis LAS/LAZ, filter | [pdal.io copyright](https://pdal.io/en/stable/copyright.html), [apps](https://pdal.io/en/stable/apps/index.html) |
| CloudCompare | GPL | C2C, M3C2 (plugin), tampilan visual | [cloudcompare.org](https://www.cloudcompare.org/main.html) |

Halaman apps PDAL tidak menyebut perintah `diff`; fungsi hitung selisih antar cloud tidak terkonfirmasi di PDAL, jadi pembanding kita tulis sendiri. Karena CloudCompare berlisensi GPL, ia hanya dipakai sebagai alat luar (proses terpisah/manual), bukan dependensi yang di-link ke biner kita (pertimbangan lisensi: konfirmasi di ADR-007).

## Usulan

Metrik yang direkam per penerbangan (semua ambang TBD dari baseline; tidak ada angka lulus/gagal sebelum itu):

| Lapis | Metrik | Keterangan |
|---|---|---|
| Trajektori vs CloudStation | bias, simpangan baku, RMS, P95, maks untuk E, N, U dan roll, pitch, yaw | setelah penyelarasan waktu; dipisah lurus/belokan/celah GNSS |
| Trajektori internal | simpangan baku posisi/sikap dari smoother, jumlah dan lama celah GNSS, status fix PPK (rasio fix) | dari keluaran RTKLIB dan filter |
| Point cloud vs CloudStation | C2C: rata-rata, RMS, P50, P95, maks; M3C2: rata-rata dan simpangan baku di area datar; jumlah titik dan kepadatan | cloud padat sebagai referensi; sebutkan parameter |
| Antar-swath | selisih vertikal tumpang-tindih (RMSDv), presisi permukaan halus (RMSDv) pada patch datar | kelas USGS sebagai pembanding informatif |
| Vs GCP | n, bias, RMSEz, simpangan baku, selisih per titik; dipisah NVA dan VVA; RMSE3D bila horizontal ada | catat akurasi survei GCP; n < 30 ditandai indikatif |
| Operasional | waktu proses, memori puncak, versi biner dan commit, parameter | untuk deteksi regresi |

Aturan: tes akurasi membandingkan dengan angka di `data/MANIFEST.md` (AGENTS.md §6), bukan angka tertanam. Baseline pertama (hasil CloudStation yang diukur dengan metrik yang sama) menentukan ambang; ambang dicatat sebagai keputusan manusia (§14 AGENTS.md).

Langkah: (1) tulis `validate` sebagai CLI yang menghasilkan satu berkas JSON/Markdown laporan per penerbangan; (2) uji silang beberapa angka dengan CloudCompare secara manual pada satu penerbangan; (3) perbandingan trajektori dulu karena paling murah dan menangkap kesalahan waktu/sudut.

## Pertanyaan terbuka

1. Kelas kualitas USGS atau tingkat ASPRS mana yang menjadi target (atau hanya informatif)?
2. Jumlah GCP per penerbangan sampel; apakah cukup untuk 30 checkpoint (NVA) atau hanya indikatif; akurasi survei GCP; datum vertikal (elipsoid atau geoid) dan hubungannya dengan ALTITUDE MSL dari sbgECom.
3. Apakah CloudStation memberi trajektori yang bisa dibandingkan (format SBET/ekspor), atau hanya LAS?
4. Definisi RMSDv dan prosedur uji swath di teks LBS 2025 rev. A, dan rumus kelas akurasi ASPRS Edition 2: belum dibaca.
5. Cara menilai akurasi horizontal tanpa target yang jelas di cloud.
6. Lisensi pemakaian CloudCompare sebagai alat verifikasi (GPL, proses terpisah) dan apakah cukup.

## Sumber

- https://www.usgs.gov/ngp-standards-and-specifications/adopt-updated-accuracy-standards (dibuka)
- https://www.usgs.gov/ngp-standards-and-specifications/lidar-base-specification-tables (dibuka)
- https://lidarmag.com/2023/10/06/the-asprs-positional-accuracy-standards-edition-2/ (dibuka)
- https://pdal.io/en/stable/copyright.html (dibuka)
- https://pdal.io/en/stable/apps/index.html (dibuka)
- https://www.cloudcompare.org/main.html (dibuka)
- https://www.cloudcompare.org/doc/wiki/index.php/Cloud-to-Cloud_Distance (dibuka)
- https://www.cloudcompare.org/doc/wiki/index.php/M3C2_(plugin) (dibuka)
- https://arxiv.org/abs/1302.1183 (hanya hasil pencarian, tidak dibuka)
- https://old.asprs.org/?p=28259 (hanya hasil pencarian, tidak dibuka)
