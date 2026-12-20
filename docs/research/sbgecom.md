# Riset: protokol biner sbgECom (SBG Systems)

Tanggal riset: 2026-12-20. Status: draf untuk ADR dan SPEC `parse`. Semua isi di bawah ditulis ulang dengan kata sendiri dari dokumentasi publik; tidak ada kode yang disalin.

## Ringkasan

- sbgECom adalah protokol biner proprietari SBG Systems untuk keluaran data dan komunikasi perangkat. Dokumentasi publik (Doxygen) tersedia per versi di developer.sbg-systems.com.
- Frame standar: `0xFF 0x5A`, MSG, CLASS, LENGTH (2 byte), DATA (0..4086 byte), CRC (2 byte), ETX `0x33`. Semua field multi-byte little-endian.
- CRC-16: polinomial `0x8408` (bentuk reflected), nilai awal 0, mencakup MSG sampai akhir DATA (LENGTH ikut terhitung; SYNC, CRC, ETX tidak).
- Setiap log punya TIME_STAMP uint32 dalam mikrodetik sejak perangkat menyala (monotonik). Pesan UTC_TIME menjembatani TIME_STAMP ke GPS TOW dan UTC.
- Repo sbgECom di GitHub berlisensi MIT. Kita tetap menulis parser sendiri (clean-room) dari spesifikasi ini, bukan menyalin pustaka.
- Dua hal belum terkonfirmasi: nilai numerik kelas LOG_ECOM_0 (dokumen saling bertentangan, lihat di bawah) dan apakah berkas `.sbg` hanyalah gabungan mentah frame.

## Temuan

### 1. Struktur frame standar
Sumber: [protokol biner v5.8](https://developer.sbg-systems.com/sbgECom/5.8/md_doc_2binary_protocol.html), dikonfirmasi tabel kelas dan CRC di [v6.1](https://developer.sbg-systems.com/sbgECom/6.1/md_doc_2binary_protocol.html).

| Field | Byte | Nilai / arti |
|---|---|---|
| SYNC 1 | 1 | `0xFF` |
| SYNC 2 | 1 | `0x5A` |
| MSG | 1 | ID pesan dalam kelas |
| CLASS | 1 | kelas pesan, MSB = 0 untuk frame standar |
| LENGTH | 2 | panjang DATA, 0..4086 |
| DATA | 0..4086 | muatan |
| CRC | 2 | CRC-16 |
| ETX | 1 | `0x33` |

Total frame maksimum 4096 byte. Multi-byte little-endian, termasuk LENGTH dan CRC.

### 2. CRC (tepatnya)
Sumber: halaman protokol v5.8 dan v6.1 di atas.
- 16-bit, polinomial `0x8408`, nilai awal 0.
- Cakupan: dari field MSG hingga akhir DATA. Karena LENGTH berada di antaranya, ia ikut. SYNC, CRC, dan ETX tidak ikut.
- Cara hitung (deskripsi dokumen): per byte, XOR ke CRC, lalu 8 kali geser kanan satu bit dan XOR dengan polinomial bila bit yang keluar adalah 1. Dokumen menyebut implementasi bertabel ada di `common/crc/sbgCrc.c` pada pustaka.
- Catatan kehati-hatian: hasil pencarian menunjukkan halaman Doxygen ROS lama menyebut cakupan "seluruh frame tanpa SYNC, STX, CRC, ETX" (sumber: [sbgEComProtocol.c di ros.org](https://docs.ros.org/en/api/sbg_driver/html/sbgEComProtocol_8c_source.html), hanya terlihat di cuplikan hasil pencarian, halamannya tidak saya buka). Itu konsisten dengan penjelasan di atas, tetapi akan diuji dengan data nyata (test: CRC semua frame di satu berkas harus cocok).
- Varian CRC-16 persis (apakah "KERMIT" / reflected 0x1021 dengan init 0): polinomial reflected `0x8408` setara 0x1021 non-reflected, init 0, tanpa XOR akhir. Ini kesimpulan saya sendiri, bukan kutipan: asumsi, verifikasi dengan test vector dari frame nyata.

### 3. Frame besar (extended)
Sumber: protokol v5.8.
- Ditandai dengan MSB CLASS = 1 (`0x80`). Hanya dipakai untuk perintah `SBG_ECOM_CMD_API_GET/POST`, bukan untuk keluaran log biner.
- Setelah LENGTH ada TX ID (1 byte), PAGE IDX (2), NR PAGES (2), lalu DATA parsial (0..4081). LENGTH = panjang data + 5. CRC dan ETX sama.
- Implikasi: untuk berkas log penerbangan, parser v0.1 cukup memakai frame standar; frame besar boleh dilewati atau dicatat sebagai tidak didukung (asumsi: berkas log lapangan tidak berisi respons perintah).

### 4. Kelas pesan
Sumber: [protokol v6.1](https://developer.sbg-systems.com/sbgECom/6.1/md_doc_2binary_protocol.html).

| Kelas | Nilai (hex) menurut halaman protokol | Isi |
|---|---|---|
| LOG_ECOM_0 | 0x00 | keluaran biner utama (data dan status) |
| LOG_ECOM_1 | 0x01 | cadangan, belum dipakai |
| LOG_NMEA_0 | 0x02 | NMEA standar |
| LOG_NMEA_1 | 0x03 | NMEA proprietari `$P` |
| LOG_THIRD_PARTY_0 | 0x04 | format pihak ketiga |
| LOG_NMEA_GNSS | 0x05 | NMEA dari data GNSS |
| CMD_0 | 0x10 | perintah konfigurasi dan kueri |

**KONFLIK DOKUMEN.** Halaman [binary_messages v6.1](https://developer.sbg-systems.com/sbgECom/6.1/binary_messages.html) menulis kalimat "`SBG_ECOM_CLASS_LOG_ECOM_0 (0x01)` ...", sedangkan halaman protokol (v5.8 dan v6.1) memberi 0x00. Saya tidak dapat menyelesaikannya dari dokumen. Penanganan: parser jangan mengeraskan satu angka dari dokumen; ambil nilai dari histogram (MSG, CLASS) pada data uji nyata, lalu catat di SPEC. Status: belum terkonfirmasi.

### 5. ID pesan (kelas LOG_ECOM_0)
Sumber: [binary_messages v6.1](https://developer.sbg-systems.com/sbgECom/6.1/binary_messages.html). ID ditulis sebagai angka desimal di halaman (halaman tidak menyatakan konvensi secara eksplisit; asumsi: desimal).

| Log | ID | Ukuran muatan |
|---|---|---|
| UTC_TIME | 2 | 33 |
| IMU_DATA (usang) | 3 | 58 |
| EKF_EULER | 6 | 40 |
| EKF_QUAT | 7 | 44 |
| EKF_NAV | 8 | 72 |
| EVENT_C | 26 | 14 |
| GPS1_RAW | 31 | variabel, maks 4086 |
| GPS2_RAW | 38 | variabel |
| IMU_SHORT | 44 | 32 |
| EKF_STATUS | 63 | tidak dibaca (hanya disebut sebagai pengganti SOLUTION_STATUS) |

### 6. IMU_SHORT (ID 44), 32 byte
Sumber: binary_messages v6.1.

| Offset | Field | Tipe | Konversi ke SI |
|---|---|---|---|
| 0 | TIME_STAMP | uint32 | mikrodetik sejak menyala |
| 4 | IMU_STATUS | uint16 | bitmask |
| 6, 10, 14 | ACCEL X, Y, Z | int32 | bagi 1048576 untuk m/s² |
| 18, 22, 26 | RATE X, Y, Z | int32 | bagi 67108864 untuk rad/s (skala standar); bagi 12304174 bila bit "high scale" aktif |
| 30 | TEMPERATURE | int16 | bagi 256 untuk derajat C |

Bit IMU_STATUS: 0 COM_OK, 1 STATUS_BIT, 2-4 BIT akselerometer X/Y/Z, 5-7 BIT giro X/Y/Z, 8 ACCELS_IN_RANGE, 9 GYROS_IN_RANGE, 10 GYROS_USE_HIGH_SCALE. Dokumen: perangkat pindah ke skala tinggi bila ada laju sudut melebihi sekitar 1833 derajat/detik; angka 12304174 dan 67108864 dikutip dari dokumen, tidak saya turunkan sendiri.

Catatan: frame IMU_SHORT hanya membawa inkremen/nilai sesaat per sampel; apakah nilainya laju (rate) atau delta-sudut mengikuti kolom "RATE" di dokumen (rad/s). Pemeriksaan: besar gravitasi pada diam harus mendekati 9,8 m/s².

### 7. IMU_DATA (ID 3, usang), 58 byte
Dokumen menyatakan sebaiknya tidak dipakai. Field: TIME_STAMP uint32 (µs), IMU_STATUS uint16, ACCEL_0 XYZ float (m/s²), GYRO_0 XYZ float (rad/s), TEMPERATURE float (°C), lalu ACCEL_1 dan GYRO_1 yang nilainya identik dengan set 0 (kompatibilitas). Offset: status 4, accel0 6, gyro0 18, temp 30, accel1 34, gyro1 46. Sumber: binary_messages v6.1. Perlu dilihat apakah log Qube memakai ini; asumsi: tidak.

### 8. UTC_TIME (ID 2), 33 byte
Sumber: binary_messages v6.1.

| Offset | Field | Tipe | Catatan |
|---|---|---|---|
| 0 | TIME_STAMP | uint32 | µs sejak menyala |
| 4 | TIME_STATUS | uint16 | bitfield, lihat bawah |
| 6 | YEAR | uint16 | |
| 8 | MONTH | uint8 | 1-12 |
| 9 | DAY | uint8 | |
| 10 | HOUR | uint8 | |
| 11 | MIN | uint8 | |
| 12 | SEC | uint8 | 0-60 (60 saat leap second) |
| 13 | NANOSEC | uint32 | ns |
| 17 | GPS_TOW | uint32 | ms, waktu minggu GPS |
| 21 | CLK_BIAS_STD | float | detik, 1 sigma |
| 25 | CLK_SF_ERROR_STD | float | persen |
| 29 | CLK_RESIDUAL_ERR | float | detik, selisih PPS GNSS terhadap jam internal |

TIME_STATUS: bit 0 HAS_CLOCK_INPUT (PPS valid); bit 1-4 CLOCK_STATE (0 error, 1 free-running, 2 steering ke PPS, 3 valid/konvergen); bit 5 UTC_IS_ACCURATE; bit 6-9 UTC_STATUS (0 invalid, 1 init tanpa leap second, 2 init penuh).

Catatan penting untuk GPST: UTC_TIME memberi GPS_TOW (ms) tetapi dokumen yang saya baca tidak menyebut nomor minggu GPS. Nomor minggu harus dihitung dari tanggal UTC (YEAR/MONTH/DAY) plus offset leap second; leap second yang berlaku tidak ada di tabel ini. Itu asumsi desain, bukan fakta dokumen. Juga: resolusi GPS_TOW hanya ms, sedangkan NANOSEC lebih halus; pilih satu sumber dan uji konsistensinya.

### 9. Hubungan TIME_STAMP perangkat dengan waktu GPS
Sumber: binary_messages v6.1.
- Setiap log membawa TIME_STAMP monotonik dalam µs sejak perangkat menyala (kutipan inti: stempel waktu monoton dalam mikrodetik sejak sensor dinyalakan).
- UTC_TIME mengaitkan TIME_STAMP dengan GPS TOW/UTC. Dokumen memberi contoh: waktu GPS suatu log = GPS_TOW dari UTC_TIME terakhir yang valid + selisih TIME_STAMP sejak UTC_TIME itu, dibungkus per minggu.
- uint32 µs melingkar sekitar 4294,97 detik (sekitar 71,6 menit); angka ini hitungan saya dari 2^32 µs, bukan kutipan. Parser wajib menangani wrap-around (penerbangan lebih dari 71 menit atau perangkat menyala lama). Dokumen yang saya baca tidak membahas wrap; asumsi: ya terjadi.
- Konversi UTC dilakukan alat `sbgBasicLogger` dalam pustaka (disebut dokumen), tanpa kita baca kodenya.

### 10. EKF_EULER (6), EKF_QUAT (7), EKF_NAV (8)
Sumber: binary_messages v6.1. Semua diawali TIME_STAMP uint32 µs.

EKF_EULER (40 byte): ROLL, PITCH, YAW float rad (yaw = heading geografis) di offset 4/8/12; akurasi 1 sigma roll/pitch/yaw float rad di 16/20/24; SOLUTION_STATUS uint32 (usang) di 28; MAG_DECL float di 32; MAG_INCL float di 36.

EKF_QUAT (44 byte): Q0 (W), Q1 (X), Q2 (Y), Q3 (Z) float di 4/8/12/16; akurasi roll/pitch/yaw 1 sigma float (rad) di 20/24/28; SOLUTION_STATUS di 32; MAG_DECL 36; MAG_INCL 40.

EKF_NAV (72 byte): kecepatan N/E/D float m/s (4/8/12); akurasi kecepatan 1 sigma (16/20/24); LATITUDE double derajat (28); LONGITUDE double derajat (36); ALTITUDE double meter, MSL (44); UNDULATION float meter (52); akurasi lintang, bujur, tinggi 1 sigma float meter (56/60/64); SOLUTION_STATUS uint32 (68). Dokumen: tinggi elipsoid = altitude + undulation. Penting: ALTITUDE berbasis MSL, bukan elipsoid.

SOLUTION_STATUS usang, digantikan EKF_STATUS (ID 63). Bit 0-3 mode (0 tak terinisialisasi, 1 vertical gyro, 2 AHRS, 3 usang, 4 navigasi penuh); bit 4 attitude valid; 5 heading valid; 6 velocity valid; 7 position valid; bit 27 alignment dan konvergensi error sensor selesai; sisanya sumber aiding. Detail layout EKF_STATUS: tidak diverifikasi.

Konvensi sumbu body, urutan rotasi Euler, definisi sudut dan kerangka acuan IMU terhadap perangkat: tidak ditemukan di halaman yang saya baca (asumsi: ada di manual perangkat/Firmware Reference Manual; belum dibuka). Wajib dicari sebelum georeferensi.

### 11. GPS1_RAW (ID 31)
Sumber: binary_messages v6.1. Isi: aliran biner receiver GNSS apa adanya (tanpa modifikasi) untuk post-processing, maksimum 4086 byte per entri agar muat dalam satu frame. Dokumen tidak menyatakan apakah satu pesan receiver dapat terpotong di antara entri; untuk RTCM_RAW dokumen menyebut pemecahan, untuk GPS1_RAW tidak. Parser harus menyambung aliran bytes lintas frame dan mencari batas pesan receiver sendiri. Jenis receiver dan format pesan (mis. UBX vs. lain) tidak dikonfirmasi dari dokumen; AGENTS.md menyebut "UBX → RINEX" sehingga asumsi: u-blox. Ini keluarannya untuk PPK via RTKLIB (convbin).

### 12. EVENT_C (ID 26), 14 byte
Sumber: binary_messages v6.1.

| Offset | Field | Tipe |
|---|---|---|
| 0 | TIME_STAMP (waktu event pertama dalam jendela 5 ms terakhir) | uint32 µs |
| 4 | EVENT_STATUS | uint16 |
| 6, 8, 10, 12 | TIME_OFFSET_0..3 (offset event ke-2..ke-5 dari TIME_STAMP) | uint16 µs |

EVENT_STATUS: bit 0 overflow (event lebih cepat dari 1 kHz), bit 1-4 offset 0-3 valid. Offset tak terpakai bernilai 0. Tidak ada field status jam. Event C diasumsikan sebagai kanal masukan yang dipakai untuk mencatat waktu pemicu kamera; kaitan kanal C dengan kamera Qube tidak terkonfirmasi dari dokumen SBG (asumsi, cek manual YellowScan).

### 13. Berkas `.sbg`
- Dokumen protokol yang saya baca tidak menyebut berkas `.sbg` maupun penyimpanan log; hanya soal transmisi frame.
- Pustaka sbgECom menyertakan `sbgBasicLogger` yang dapat membaca pesan sbgECom dari berkas biner dan mengubahnya ke teks ([README repo](https://github.com/SBG-Systems/sbgECom), serta ringkasan hasil pencarian tentang alat tersebut). Itu mengindikasikan bahwa aliran biner mentah memang dapat disimpan ke berkas.
- Halaman Qinertia (input format SBG) muncul di hasil pencarian tetapi gagal dibuka (timeout), jadi isinya tidak dikonfirmasi.
- Kesimpulan: `.sbg` sebagai gabungan frame sbgECom mentah adalah **asumsi**. Uji dengan data nyata: mulai di offset 0, cari `FF 5A`, validasi CRC dan ETX, hitung berapa persen byte tercakup oleh frame valid; byte di luar frame (header berkas, sisa terpotong) dicatat. Pembacaan data uji dilakukan lewat alat ekstraksi kita, bukan membaca isi `data/` ke konteks.

### 14. Lisensi repo sbgECom
- Repo `SBG-Systems/sbgECom` berlisensi MIT (README; teks lengkap di `LICENSE.md`). Sumber: [github.com/SBG-Systems/sbgECom](https://github.com/SBG-Systems/sbgECom).
- MIT mengizinkan pemakaian, tetapi keputusan proyek adalah clean-room: spesifikasi diambil dari dokumentasi dan data, kode tidak disalin. Pertanyaan apakah pembacaan kode MIT dianggap mencemari "clean-room" diserahkan kepada pemilik (ADR-007/ADR-000).
- Repo hanya menerima issue, bukan pull request.

## Usulan

1. Parser `rustation-parse` untuk `.sbg`: mesin pemindai byte yang mencari `FF 5A`, memeriksa panjang, CRC (MSG..DATA), dan ETX `0x33`; resinkronisasi bila gagal; laporan byte yang dilewati (dengan offset).
2. Decode awal hanya: UTC_TIME, IMU_SHORT, EKF_NAV/EULER/QUAT, GPS1_RAW, EVENT_C. Kelas dan ID lain dihitung dan dilaporkan di `rustation info`.
3. Penanganan waktu: modul tunggal yang mengubah (TIME_STAMP, UTC_TIME terakhir yang valid, status jam) menjadi GPST, dengan penanganan wrap uint32 dan penolakan UTC_TIME yang statusnya tidak akurat.
4. Test: vektor CRC dari frame nyata di fixture kecil; test properti (decode-encode konsisten, potongan acak tidak panic); fuzzing parser frame.
5. Konfirmasi nilai kelas LOG_ECOM_0 lewat data, lalu tulis di SPEC.

## Pertanyaan terbuka

1. Nilai CLASS LOG_ECOM_0: 0x00 atau 0x01 (dokumen bertentangan).
2. Apakah `.sbg` murni gabungan frame, atau ada header/trailer?
3. Versi sbgECom di firmware Qube 240 (set pesan berubah antar versi); layout di atas dari dokumentasi v6.1 dan v5.8.
4. Apakah log Qube memuat IMU_DATA, IMU_SHORT, atau keduanya, dan laju sampelnya.
5. Nomor minggu GPS dan offset leap second: dihitung sendiri dari tanggal UTC; tidak ada di UTC_TIME.
6. Konvensi sumbu dan sudut (body NED/FRD, urutan Euler) dan lever arm: butuh Firmware Reference Manual, belum dibuka.
7. Jenis receiver GNSS dan format dalam GPS1_RAW; skema pemotongan antar frame.
8. Peran EVENT_C (kamera? PPS LiDAR?) pada Qube.
9. Apakah wrap uint32 TIME_STAMP terjadi dan bagaimana UTC_TIME menanganinya.

## Sumber

- https://developer.sbg-systems.com/sbgECom/5.8/md_doc_2binary_protocol.html (dibuka)
- https://developer.sbg-systems.com/sbgECom/6.1/md_doc_2binary_protocol.html (dibuka)
- https://developer.sbg-systems.com/sbgECom/6.1/binary_messages.html (dibuka; hanya 100000 dari 135339 karakter terbaca)
- https://developer.sbg-systems.com/sbgECom/6.1/ (dibuka; halaman pengantar)
- https://github.com/SBG-Systems/sbgECom (dibuka; lisensi MIT)
- https://docs.ros.org/en/api/sbg_driver/html/sbgEComProtocol_8c_source.html (hanya muncul di hasil pencarian, tidak dibuka)
- https://support.sbg-systems.com/sc/qd/3.1/reference-manual/input-formats/sbg-systems (dicoba, timeout; tidak dibuka)
