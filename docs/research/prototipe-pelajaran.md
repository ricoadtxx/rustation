# Pelajaran dari prototipe Python (ys2las)

## Ringkasan

Prototipe `ys2las` (Python 3.11+, PyQt6, versi 0.0.1, dipakai internal) sudah menjalankan seluruh alur: dari `.sbg`/`.hesai`/`.ys` sampai LAS, termasuk PPK, filter INS 24 state dengan smoother RTS, strip adjustment dengan GCP, dan pewarnaan dari foto. Dokumen ini merangkum dokumentasinya sebagai bahan ADR-000.

Prototipe hanya prior art (AGENTS.md §1). Tidak ada target paritas, tidak ada golden file, dan kodenya tidak disalin. Angka dan temuan di bawah adalah hipotesis awal yang harus diukur ulang oleh RUSTATION terhadap CloudStation dan GCP.

Sumber yang dibaca (hanya dokumen, tanpa kode): `README.md`, `ROADMAP.md`, `CHANGELOG.md`, `docs/architecture.md`, `docs/validation.md`, `docs/formats.md` di `f:\0000. REVERSE ENGINEERING\01. CLOUD STATION\code`. Label status dari prototipe dipertahankan: [T] terkonfirmasi, [H] hipotesis, [?] tidak diketahui.

## Temuan yang berguna

### Format
- `.sbg` adalah frame sbgECom yang langsung berurutan, tanpa header file: sync `FF 5A`, ID u8, class u8, panjang u16 LE, payload, CRC-16 (poli 0x8408 reflected, init 0, dihitung dari byte ID sampai akhir payload), ETX `0x33`. Pada satu penerbangan: 100% byte terurai, 0 CRC gagal. [T]
- Timestamp `.sbg` adalah jam internal µs sejak boot, bukan GPST. Pemetaannya ke GPST lewat UTC_TIME (msg 2); jam sudah terkunci ke GPS (drift 0 ppm). Leap second 18 s. Ada quirk firmware: TOW bernilai `x.999`. [T]
- IMU_SHORT (msg 44) 200 Hz hanya ada di `.sbg`. `.ys` berisi salinan identik frame sbgECom, tetapi memakai IMU_DATA 100 Hz dan tidak memuat GPS1_RAW, sehingga PPK harus memakai `.sbg`. [T]
- GPS1_RAW (msg 31) berisi aliran u-blox UBX (RAWX/SFRBX). Epoch rover jatuh di x.4 s, tidak di detik bulat. [T]
- `.hesai`: header 389 B, lalu paket 820 B protokol 6.1. Waktu paket memakai UTC (+18 s menjadi GPST) [H kuat]. Hanya azimut 90–270° yang tersimpan; sekitar 0,5% paket hilang. [T]
- Lever arm di tag 0x0C `.ys` adalah lever arm antena GNSS, bukan lidar. Lever arm dan boresight lidar diambil dari `.profile`. [T]
- File `.profile`, `.camera`, dan `YS-*.json` memuat serial dan nilai kalibrasi. Prototipe menganggapnya sensitif: serial disamarkan dan nilai tidak pernah ditulis ke dokumentasi.

### GNSS dan PPK
- RTKLIB demo5 / RTKLIB_EX 2.5.1 (BSD-2) dipanggil sebagai proses eksternal (`convbin`, `rnx2rtkp`) dan dibundel di rilis Windows. [T]
- Pengaturan: kinematic, L1+L2, GPS+GLO+GAL, combined, elmask 15°, AR continuous, `misc-timeinterp=on` (karena rover x.4 s dan base detik bulat).
- Ephemeris dari rover (SFRBX) setara atau lebih baik daripada nav base. Nav base yang dipecah per sistem (mis. `.26G` saja) membuat fix 0%. [T]
- SNR mask L1 35 dB-Hz untuk rover dan base menaikkan fix di penerbangan hutan dari 4,9% menjadi 100%. Sumber masalahnya multipath di base, bukan kanopi. Mask harus dimatikan bila RINEX tidak memuat SNR, karena kalau tidak semua satelit dibuang. [T]
- Sigma float RTKLIB terlalu yakin (sdU 1,2 cm padahal meleset 48–83 cm). Prototipe memberi sigma float minimal 30 cm ke filter INS. [T]

### Trajektori dan georeferensi
- Konvensi: badan FRD (SBG), sikap Rz(yaw)·Ry(pitch)·Rx(roll), `R_bs` (sensor → badan) dipilih dari 24 kandidat lewat QC. [T via QC]
- Titik acuan SBET CloudStation berjarak beberapa desimeter dari titik IMU (nilainya tidak ditulis di sini). Tanpa offset itu, ekuivalen horizontal memburuk (22,7 → 12,3 cm). [T]
- Boresight per beam jelas lebih baik daripada global. Galat antarjalur awal 7,5 → 5,7 cm. [T]
- SBET prototipe vs SBET CloudStation di jalur survei: median 0,8 cm, p95 2,0 cm (sample1). [T, 1 penerbangan]
- Tinggi masih ellipsoid tanpa geoid, dan tidak ada transformasi datum.

### Strip adjustment dan GCP
- Metrik bidang-ke-bidang antarjalur (sel 2 m, PCA) dengan solver IRLS Huber. Mode per jalur, sampel 1/16 paket, 3 iterasi. [T]
- Gauge kerangka badan diperlukan supaya roll/pitch boresight bisa dibedakan dari rotasi strip. [T, sintetis]
- GCP: satu geser vertikal blok, dengan deteksi CRS otomatis dari ±26 kandidat EPSG. Sisa 3–5 cm berpola kemiringan blok yang belum dimodelkan. [T/H]
- Medan bervegetasi (sample2) hampir tidak punya bidang ketat, jadi butuh fitur lain seperti titik tanah. [T]

### Pewarnaan
- Pasangan foto ke-i ↔ EVENT_C ke-(i+1) (event pertama tanpa foto). [H kuat, 1 penerbangan]
- Latensi 0,42 s dari perbandingan dengan CloudStation, dan sudut kecil boresight `.camera` tidak diterapkan. Arti `time-offset` belum diketahui. [H kuat]
- Warna foto lebih gelap daripada CloudStation. Jalur ortomosaik cocok (korelasi ≥ 0,93).

### Angka acuan CloudStation yang tercatat di dokumen prototipe (sample1)
Angka-angka ini dikutip prototipe dari laporan CloudStation. Kandidat untuk `data/MANIFEST.md`, setelah pemilik mengonfirmasi dari laporan aslinya:
- Strip adjustment CloudStation (Robust, 3 iterasi): galat absolut mean 7,3 → 5,8 cm, std 5,9 → 4,7 cm, RMSE 9,4 → 7,5 cm.
- GCP CloudStation: 1 dari 5 GCP dipakai, 0,174 → 0,048 m.
- Folder prototipe juga merujuk berkas acuan yang tidak ada di `data/` repo ini: `.LiData` CloudStation (point cloud berwarna), SBET CloudStation, dan berkas GCP 5 titik.

## Pelajaran proses
- Prototipe banyak menghabiskan waktu menebak konvensi (frame, Euler, tanda, latensi) dengan skrip eksplorasi. Hasilnya berupa tabel di dokumen, bukan test otomatis.
- Validasi dijalankan lewat skrip ad hoc di `scripts/validation/`, dengan angka ditulis tangan di `validation.md`.
- Hampir semua temuan hanya diuji pada satu penerbangan.
- Tipe waktu dan frame hanya berupa konvensi `float` detik dan dokumentasi, tidak ditegakkan oleh tipe.
- Batas lapisan sudah baik: modul non-GUI tidak mengimpor Qt.

## Usulan perbedaan konkret untuk ADR-000
Diajukan untuk disetujui pemilik.

1. **Bahasa dan distribusi**: Rust, satu executable Windows. Tidak ada runtime Python atau virtualenv di mesin pengguna.
2. **Waktu bertipe**: satu tipe GPST. Konversi jam sensor, UTC, dan EVENT_C hanya lewat satu modul ber-test. Prototipe memakai `float` detik dengan konvensi.
3. **Frame bertipe**: kerangka koordinat (sensor, badan, NED/ENU, ECEF, peta) ditegakkan oleh tipe, dan konvensi sudut dicatat dengan contoh numerik. Prototipe hanya mencatatnya dalam tabel dokumen.
4. **Validasi sebagai kode**: crate `validate` membaca angka acuan dari `data/MANIFEST.md` dan menghasilkan laporan yang bisa diulang. Prototipe memakai skrip ad hoc dan angka di dokumen.
5. **Dibangun bertahap dengan baseline terukur**: irisan end-to-end pertama memakai EKF real-time dari `.sbg`, lalu setiap langkah (PPK, INS, strip, warna) diukur terhadap langkah sebelumnya.
6. **Kalibrasi bisa ditimpa pengguna**: pengaturan per proyek atau per penerbangan bisa mengganti `.profile`/`.camera`, dan kalibrasi yang dipakai tercatat di setiap laporan.
7. **Uji di lebih dari satu penerbangan**: setiap konvensi dan default (latensi foto, pasangan EVENT_C, SNR mask) wajib diuji di sample1 (terbuka) dan sample2 (hutan).
8. **Galat bertipe tanpa panic**, plus property test dan fuzzing untuk semua parser.
9. **Determinisme dan toleransi terpusat**: urutan reduksi paralel ditetapkan, dan toleransi numerik berada di satu modul.
10. **Yang sengaja dipertahankan sebagai titik awal (bukan paritas)**: RTKLIB sebagai proses eksternal, ephemeris dari rover, SNR mask L1 35 dB-Hz yang dimatikan bila tidak ada SNR, boresight per beam, dan lever arm lidar dari `.profile`. Semuanya harus diukur ulang.

## Pertanyaan terbuka untuk pemilik
- Apakah keluaran CloudStation (SBET, `.LiData`/LAS, laporan strip, GCP) untuk sample1 dan sample2 ada di folder `01. CLOUD STATION`? Kalau ada, bisakah disalin ke `data/` sebagai acuan (exit criterion Tahap 0 #3)?
- Apakah sample1 di repo ini sama dengan sample1 prototipe? Ukuran `.sbg` sama (33.141.883 byte), jadi kemungkinan besar sama.
- Apakah serial pemindai boleh tercatat di dokumen repo? Prototipe menganggapnya sensitif.
