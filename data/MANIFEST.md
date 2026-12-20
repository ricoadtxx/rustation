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

Berlaku untuk kedua penerbangan (`sample1` dan `sample2`).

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

Angka acuan CloudStation: `TODO` (belum ada keluaran CloudStation di folder ini). Dokumen prototipe mengutip angka laporan CloudStation untuk penerbangan ini (strip adjustment dan GCP; lihat `docs/research/prototipe-pelajaran.md`). Angka itu baru dipakai setelah pemilik mengonfirmasinya dari laporan aslinya. Yang dibutuhkan:
- versi CloudStation dan pengaturan yang dipakai;
- persentase fix PPK pada jalur survei;
- jalur berkas SBET dan LAS keluaran CloudStation (disimpan di `data/`, di luar git);
- statistik acuan (jumlah titik, rentang waktu, residual strip, residual GCP bila ada).

## Penerbangan `sample2`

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

Angka acuan CloudStation: `TODO` (daftar kebutuhan sama dengan `sample1`).

## GCP

Belum ada berkas GCP di `data/`: `TODO` pemilik.

## Celah terhadap kebutuhan ROADMAP Tahap 0

- Angka acuan CloudStation belum ada untuk kedua penerbangan.
- Contoh di AGENTS.md §9 memakai jalur `hutan/<berkas>`, sedangkan folder di sini bernama `sample1` dan `sample2`. Pemilik perlu memutuskan: ganti nama folder, atau sesuaikan contoh di AGENTS.md.
