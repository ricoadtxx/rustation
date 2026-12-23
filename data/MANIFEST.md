# MANIFEST data uji

Satu-satunya berkas di `data/` yang masuk git (AGENTS.md §6, §15). Data mentah, GCP, dan data klien tidak boleh di-commit.

Isi tiap penerbangan: medan, berkas, info base station, dan angka acuan CloudStation. Tes akurasi membaca angka dari sini, bukan dari kode.

Daftar berkas di bawah diambil dari metadata sistem berkas (nama dan ukuran), tanpa membuka isinya. Keterangan jenis berkas yang ditandai "dugaan" disimpulkan dari ekstensi dan perlu dikonfirmasi pemilik.

Lokasi folder ini di mesin dev diberikan lewat `RUSTATION_DATA` (lihat AGENTS.md §9).

## Kalibrasi sensor (`calibration/`)

Unit sensor: serial disamarkan (`<serial>`). Serial pemindai dianggap sensitif dan tidak ditulis di repo.

| Berkas | Ukuran (byte) | Keterangan |
|---|---:|---|
| `calibration/LiDAR/<serial>_Onboard_calibration.profile` | 4165 | Kalibrasi LiDAR (mounting, lever arm, boresight per beam) |
| `calibration/Camera/<serial>_Embedded_calibration.camera` | 728 | Kalibrasi kamera bawaan |

Berlaku untuk kedua penerbangan (`sample1` dan `sample6`).

## Penerbangan `sample1`

- Tanggal: 2026-11-26 (dari nama berkas `YS-20261126-084418`; zona waktu belum dikonfirmasi).
- Medan: terbuka.
- Base station: `base_1`, receiver Spectra (header RINEX 3.01, dikonversi GPP.DLL). Koordinat ada di `koordinat_base.txt` (tinggi geodetic/ellipsoid); isinya belum dipindahkan ke sini. Datum dan tinggi antena: `TODO` pemilik.

| Berkas | Ukuran (byte) | Keterangan |
|---|---:|---|
| `YS-20261126-084418.hesai` | 6918242809 | Paket LiDAR Hesai XT32M2X |
| `YS-20261126-084418.sbg` | 33141883 | Log sbgECom (IMU, EKF, GNSS mentah) |
| `YS-20261126-084418.ys` | 24485520 | Header TLV YellowScan |
| `YS-20261126-084418.json` | 28469 | Metadata misi (dugaan) |
| `0174330b.26o` | 98017954 | RINEX observasi base (dugaan) |
| `0174330b.26p` | 728595 | RINEX navigasi campuran (dugaan) |
| `0174330b.26m` | 567 | RINEX meteorologi (dugaan) |
| `G0174B26.330` | 32510951 | Data mentah receiver base (dugaan; format belum diketahui) |
| `koordinat_base.txt` | 88 | Koordinat base station |
| `EmbeddedCameraPhotos/*.jpg` | 4802838884 total | 846 foto udara |
| `EmbeddedCameraPhotos/zBuffers/` | — | Asal belum diketahui (keluaran CloudStation?): `TODO` pemilik |

Angka acuan CloudStation: dari laporan SBET dan laporan strip adjustment vendor di bawah (keputusan pemilik 2026-12-22: laporan sudah cukup, LAS CloudStation tidak dibutuhkan).

### Laporan SBET vendor sample1 (`report_sbet/yellowscan_sbet.pdf`, 43 halaman)

Dibaca 2026-12-22 atas izin pemilik. Serial, lisensi, nama komputer, jalur berkas, koordinat base, dan nilai offset tidak disalin ke sini.

- Pemroses: YellowScan CloudStation dengan Qinertia UAV OEM 5.1.2439-hotfix. Mode Tightly Coupled PPK (Single Base), profil gerak "UAV - Survey", 3 pass (maju, mundur, gabung), tanpa pass smoothing RTS. Ephemeris broadcast.
- IMU: SBG Quanta Micro (`quantaMicroStdV1`), 200 Hz, 342 139 epoch, cakupan 100%, suhu rata-rata 47,2 °C. Receiver GNSS u-blox ZED-F9P (HPG 1.32), antena rover TRM_AV18_1.
- Pemasangan IMU ("rough alignment") X ke atas, Y ke kiri, Z ke belakang. Titik acuan SBET = "Custom", dengan offset dari IMU (nilai di laporan, sensitif). Lever arm antena di laporan [0, 0, 0].
- Base: antena TRMR4S, tinggi antena 2,0 m ke ARP, posisi manual (ITRF2020), baseline rata-rata 0,756 km, data 1 s. Perlu dicek: apakah `APPROX POSITION XYZ` di header RINEX base sudah memperhitungkan tinggi antena ini.
- CRS proyek EPSG:32750 (UTM 50S), geoid null.
- Bias IMU terestimasi: giro −82,79 / −84,65 / 355,71 °/h; akselerometer 1013,75 / 646,5 / −83,08 µg. Faktor skala: giro 5407 / 6997 / 80 ppm; akselerometer 747 / −2037 / 0 ppm. Derau getaran: akselerometer 95–129 mg, giro 3,2–4,1 °/s.
- Tipe solusi: PPK Fixed 24,99%, Fixed (Certified) 72,15%, Fixed (Inconsistent) 2,86%.

| Metrik (rata-rata / std / RMS / min / maks) | Nilai |
|---|---|
| Akurasi posisi terestimasi horizontal (m) | 0,009 / 0,005 / 0,01 / 0,008 / 0,093 |
| Akurasi posisi terestimasi vertikal (m) | 0,011 / 0,003 / 0,011 / 0,009 / 0,118 |
| Akurasi kecepatan horizontal / vertikal, RMS (m/s) | 0,0049 / 0,0034 |
| Akurasi sikap roll/pitch (°) | 0,0062 / 0,0019 / 0,0065 / 0,0048 / 0,0146 |
| Akurasi heading (°) | 0,0272 / 0,0033 / 0,0274 / 0,018 / 0,0353 |
| Separasi maju-mundur posisi horizontal (m) | 0,0146 / 0,016 / 0,0216 / 0,0 / 0,1567 |
| Separasi posisi vertikal (m) | 0,0033 / 0,0187 / 0,019 / −0,0925 / 0,107 |
| Separasi kecepatan horizontal (m/s) | 0,0152 / 0,0171 / 0,0228 / 0,0 / 0,1924 |
| Separasi sikap roll/pitch (°) | 0,0002 / 0,0183 / 0,0183 / −0,0921 / 0,0988 |
| Separasi heading (°) | 0,0214 / 0,2217 / 0,2227 / −0,4801 / 1,1785 |

Berkas SBET-nya sendiri (trajektori per epoch) belum ada di `data/`. Perbandingan trajektori per epoch (langkah 4d) menunggu berkas itu.

### Laporan strip adjustment vendor sample1 (`report_strip_adjustment/*.pdf`, 5 halaman)

Dibaca 2026-12-22 atas izin pemilik. Serial dan boresight per beam (nilai kalibrasi) tidak disalin.

- YellowScan CloudStation, metode Robust, 3 iterasi, 14 strip. Model "Qube640" (dikonfirmasi pemilik 2026-12-22: Qube 640 yang benar).
- Trajektori masukan: SBET teks keluaran CloudStation (`*sbet.txt`, tidak ada di `data/`).
- Misadjustment antar-strip global (m), awal → akhir: mean 0,073 → 0,058, std 0,059 → 0,047, RMSE 0,094 → 0,075. Per strip, RMSE akhir 0,066–0,080.
- GCP: 5 disediakan, 1 terpakai. Misadjustment GCP global (m), awal → akhir: mean 0,174 → 0,048, RMSE 0,185 → 0,048. Residual awal per strip yang mengenai GCP: 0,091–0,248.
- Hasil keluaran juga memuat boresight per beam (32 beam) yang disetel ulang.

### Berkas acuan lain sample1
- `koordinat_base.txt`: posisi resmi base (marker di tanah), tab-separated, 3 baris: `Latitude:`, `Longitude:` (derajat desimal), `Tinggi (geodetic):` (tinggi ellipsoid, m). Sama persis dengan posisi base di laporan SBET. `APPROX POSITION` header RINEX meleset 2,18 m darinya.
- `GCP ELLIPSOID.txt`: 5 GCP, tab-separated, header `ID X Y Z`; X = easting, Y = northing UTM (zona proyek 50S), Z = tinggi ellipsoid (m).

## Penerbangan `sample6`

Dokumen, ADR, dan log sesi yang ditulis sebelum 2026-12-23 menyebut penerbangan ini `sample2`.

- Tanggal: 2026-12-19 (dari nama berkas `YS-20261219-023708`; zona waktu belum dikonfirmasi).
- Medan: hutan.
- Base station: `base_2`, receiver Stonex S850+ (header RINEX 3.04). Koordinat ada di `koordinat_base.txt`; isinya belum dipindahkan ke sini. **Tinggi di berkas itu orthometric**, sedangkan PPK butuh tinggi ellipsoid: `TODO` pemilik (tinggi ellipsoid atau model geoid yang dipakai). Datum dan tinggi antena: `TODO` pemilik.

| Berkas | Ukuran (byte) | Keterangan |
|---|---:|---|
| `YS-20261219-023708.hesai` | 8097717689 | Paket LiDAR Hesai XT32M2X |
| `YS-20261219-023708.sbg` | 38497185 | Log sbgECom (IMU, EKF, GNSS mentah) |
| `YS-20261219-023708.ys` | 28422078 | Header TLV YellowScan |
| `YS-20261219-023708.json` | 28469 | Metadata misi (dugaan) |
| `BM1_3531.26O` | 137962067 | RINEX observasi base (dugaan) |
| `BM1_3531.26N` | 23004 | RINEX navigasi GPS (dugaan) |
| `BM1_3531.26G` | 15876 | RINEX navigasi GLONASS (dugaan) |
| `BM1_3531.26L` | 81324 | RINEX navigasi Galileo (dugaan) |
| `BM1_3531.26C` | 49815 | RINEX navigasi BeiDou (dugaan) |
| `BM1_3531.26Q` | 8100 | RINEX navigasi QZSS (dugaan) |
| `koordinat_base.txt` | 92 | Koordinat base station |
| `EmbeddedCameraPhotos/*.jpg` | 6390651935 total | 988 foto udara |

Angka acuan CloudStation: tidak ada (tanpa SBET, GCP, dan laporan strip adjustment; keputusan pemilik 2026-12-22). Posisi base resmi: `koordinat_base.txt` (format sama dengan sample1, tetapi baris ketiga `Tinggi (orthometric):` = tinggi orthometrik, m). Tes mengubahnya ke tinggi ellipsoid dengan undulasi geoid median EKF_NAV dari `.sbg` (model geoid internal SBG).

## Penerbangan `sample2`, `sample3`, `sample4`

Tanggal 2026-11-18, satu area survei. Medan: `TODO` pemilik. Satu RINEX base untuk ketiganya, `0174322a.26o` (navigasi `.26p`, meteorologi `.26m`), tersimpan di `sample2` dan mencakup waktu ketiga penerbangan. Angka acuan: tidak ada.

### Penerbangan `sample2`

`YS-20261118-051117`

### Penerbangan `sample3`

`YS-20261118-055842`

### Penerbangan `sample4`

`YS-20261118-064704`

## GCP

Belum ada berkas GCP di `data/`: `TODO` pemilik.

## Celah terhadap kebutuhan ROADMAP Tahap 0

- Angka acuan CloudStation belum ada untuk kedua penerbangan.
- Contoh di AGENTS.md §9 memakai jalur `hutan/<berkas>`, sedangkan folder di sini bernama `sample1`, `sample2`, dan seterusnya. Pemilik perlu memutuskan: ganti nama folder, atau sesuaikan contoh di AGENTS.md.
