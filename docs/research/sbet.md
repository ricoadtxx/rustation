# Format SBET dan smrmsg

Riset 2026-12-22 dari sumber publik saja (tanpa kode atau biner vendor). Dipakai oleh `ins/src/sbet.rs`.

## Sumber
- PDAL, daftar dimensi SBET dan smrmsg (BSD): https://raw.githubusercontent.com/PDAL/PDAL/master/io/SbetCommon.hpp
- PDAL, pembaca: https://raw.githubusercontent.com/PDAL/PDAL/master/io/SbetReader.cpp dan https://pdal.io/en/stable/stages/readers.sbet.html (sudut SBET dalam radian)
- PDAL, smrmsg: https://pdal.io/stages/readers.smrmsg.html (berisi RMS posisi, orientasi, kecepatan setelah smoothing)
- SBG Systems Qinertia, bagian "SBET Navigation Format" dan "SBET Accuracy Format": https://support.sbg-systems.com/sc/qd/latest/reference-manual/export-module
- Komentar PDAL sendiri mengakui tidak ada spesifikasi publik resmi dari Applanix. Karena itu beberapa butir di bawah `asumsi`.

## SBET (navigasi)
Berkas biner tanpa header. Satu record = 17 nilai `f64` = 136 byte, urutan tetap:

| # | Isi | Satuan |
|---|---|---|
| 1 | waktu | detik GPS dalam minggu (PDAL: `GpsTime`; SBG: detik GPS atau UTC dari epoch acuan) |
| 2 | lintang | radian, utara positif |
| 3 | bujur | radian, timur positif |
| 4 | tinggi | meter di atas ellipsoid |
| 5-7 | kecepatan utara, timur, bawah | m/s |
| 8 | roll | radian |
| 9 | pitch | radian |
| 10 | heading (yaw, arah utara sejati) | radian |
| 11 | wander angle | radian, selalu 0 (SBG menulis 0) |
| 12-14 | percepatan badan X, Y, Z | m/s^2 |
| 15-17 | laju sudut badan X, Y, Z | rad/s |

Catatan PDAL: kolom ke-2 dan ke-3 disebut Y dan X, tetapi isinya lintang lalu bujur (SBG mengonfirmasi lintang di #2).
Endian: little-endian (PDAL memakai pembaca little-endian; mesin x86). Sumber SBG tidak menyebut endian: `asumsi` sebatas PDAL.

## smrmsg (akurasi)
Record = 10 nilai `f64` = 80 byte: waktu, RMS posisi utara, timur, bawah (m), RMS kecepatan utara, timur, bawah (m/s), RMS roll, pitch, heading. Urutan dari PDAL (`smrmsgFileDimensions`). Satuan sudut: SBG menyebut menit busur (arc-minute) untuk roll, pitch, yaw; PDAL tidak mengonversi dan tidak menyebut satuan. Nama berkas lazim: `smrmsg_<nama>.out`.

## Keputusan di RUSTATION
- Titik acuan: IMU (laporan vendor sample1 memakai titik "Custom" dengan offset dari IMU, jadi posisi tidak sama persis; lihat perbandingan).
- Waktu: detik dalam minggu GPS. Penerbangan yang melewati batas minggu: galat bertipe `WeekCrossing` (format tidak punya nomor minggu).
- Kecepatan: NED (frame navigasi geografis), wander angle 0. Cocok dengan SBG (`velocityN/E/D`, wander 0).
- Roll, pitch, heading: dari matriks sikap badan (FRD) ke NED, urutan ZYX seperti `docs/frames.md`. Datar menghadap timur = heading +90 derajat (diuji). Heading ditulis di `[0, 2 pi)`: `asumsi` (sumber hanya menyebut "true heading"; rentang 0-360 adalah praktik lazim, bukan teks sumber).
- Percepatan badan: gaya spesifik (sampel IMU dikurangi bias terestimasi), frame badan FRD. Laju sudut badan: sampel giro dikurangi bias, relatif ruang inersia (bukan relatif Bumi). Kedua butir ini `asumsi` (sumber tidak menjelaskan; SBG hanya menyebut "INS body X/Y/Z").
- smrmsg: ditulis pada tiap record smoother (epoch pembaruan dan node 0,2 s), bukan pada laju IMU. Sudut dalam menit busur (SBG). `asumsi`: pembaca Applanix asli juga memakai menit busur.
- Posisi smrmsg: utara, timur, bawah (PDAL), bukan lintang, bujur (SBG).

## Perbandingan dengan laporan vendor
Sumber angka vendor: `data/MANIFEST.md`, laporan SBET sample1 (Qinertia, tightly coupled, 3 pass, tanpa RTS). Angka kita: `rustation sbet` sample1 (PPK fix 99,5 %, 1703 pembaruan dipakai, 0 ditolak, mean NIS 0,86), rata-rata sigma terhaluskan di semua record smoother.

| Besaran | RUSTATION | Vendor |
|---|---|---|
| sigma posisi horizontal rata-rata (m) | 0,0135 | 0,009 |
| sigma posisi vertikal rata-rata (m) | 0,0081 | 0,011 |
| sigma roll / pitch rata-rata (derajat) | 0,0288 / 0,0303 | 0,0062 (roll/pitch) |
| sigma heading rata-rata (derajat) | 0,1289 | 0,0272 |
| separasi maju vs terhaluskan, horizontal RMS (m) | 0,0209 | 0,0216 (maju vs mundur) |
| separasi vertikal RMS (m) | 0,0172 | 0,019 |
| separasi roll/pitch RMS (derajat) | 0,0405 | 0,0183 |
| separasi heading RMS (derajat) | 0,3885 | 0,2227 |

Yang sebanding dan yang tidak:
- Sigma posisi: sebanding dalam orde besar (1 cm). Kita memakai LC (loosely coupled) dengan solusi posisi PPK; vendor TC (tightly coupled) dengan pengamatan mentah, jadi vendor lebih yakin pada sikap.
- Sigma sikap: kita 4-5 kali lebih besar daripada vendor. Itu mencerminkan Q dan bias IMU yang kita setel konservatif (getaran 95-130 mg, `InsConfig`), bukan kesalahan yang terbukti. Tidak ada kebenaran dasar sikap, jadi angka ini hanya sigma model, bukan galat.
- Separasi: bukan besaran yang sama. Vendor membandingkan solusi maju dengan solusi mundur (dua filter lengkap); kita membandingkan solusi maju dengan hasil smoother RTS terhadap filter yang sama. Angka kita menunjukkan seberapa besar smoothing mengubah filter maju, bukan ketidakpastian filter. Posisi hampir sama (0,02 m), sikap kita lebih besar (heading 0,39 derajat) karena heading kita lebih lemah teramati tanpa pengamatan mentah.
- Titik acuan SBET vendor "Custom" dan sampel yang berbeda (342 139 epoch vendor, 340 677 record kita: awal sebelum epoch PPK pertama dibuang); perbandingan per epoch menunggu berkas SBET vendor.
- Tanpa lulus/gagal terhadap angka vendor (keputusan: laporan saja).
