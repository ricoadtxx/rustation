# Pemilihan `R_nominal` (Hesai → IMU) dan waktu paket Hesai

Tanggal: 2026-12-22. Langkah v0.1 2.4a. Alat: `cargo run --release -p rustation-geo --example axis_search -- <folder penerbangan> <folder kalibrasi LiDAR>`.

## Pertanyaan

1. `R_nominal` yang mana, dari 24 pemetaan sumbu `AxisMap::ALL`, yang memetakan frame sensor Hesai ke frame badan IMU pada Qube 240? Di atasnya, boresight `.profile` (sudut kecil) diterapkan lebih dulu (`docs/frames.md`).
2. Apakah waktu paket Hesai UTC (GPST = UTC + 18 s, sesuai manual) atau sudah GPST?

## Metode

1. **Saringan fisik.** Berkas `.hesai` hanya menyimpan azimut 90–270° (`hesai.md`), yaitu setengah putaran yang mengarah ke tanah. Kandidat dipertahankan bila arah sensor −Y (tengah setengah putaran itu) dipetakan ke komponen down badan > 0,5. Tersisa 4 kandidat: indeks 6, 7, 18, 19.
2. **Pemilihan titik.** Paket dipilih menurut posisi: paket yang pose-nya berada dalam radius 150 m dari pose di tengah penerbangan, supaya jalur yang bertumpuk ikut terambil. Pemilihan dilakukan per hipotesis waktu.
3. **Metrik.** Titik digeoreferensi dengan trajektori EKF real-time (2.3) dan kalibrasi `.profile` per beam, lalu dipindah ke NED lokal. Grid 1 m pada bidang N-E dipakai (`QC_CELL_M`), dan hanya sel dengan ≥ 10 titik (`QC_MIN_CELL_POINTS`). Sebaran per sel adalah p90 − p10 komponen down, dan metrik adalah median sebaran semua sel. Mounting yang salah membuat jalur yang bertumpuk tidak cocok, sehingga sebarannya besar.
4. **Hipotesis waktu.** UTC berarti leap 18 dari `.sbg` ditambahkan ke waktu paket; GPST berarti leap 0.

Keluaran alat hanya berisi indeks, matriks, dan angka metrik; tidak ada posisi atau nilai kalibrasi.

## Hasil (stride 1, radius 150 m, release, sekitar 86 s per penerbangan)

Median sebaran sel (m):

| Kandidat | sample1 UTC | sample1 GPST | sample2 UTC | sample2 GPST |
|---|---|---|---|---|
| 6 | 39,909 | 27,488 | 13,100 | 28,654 |
| 7 | 51,579 | 25,059 | 10,658 | 33,051 |
| 18 | 62,778 | 39,349 | 14,836 | 21,300 |
| **19** | **0,934** | 34,758 | **1,027** | 19,607 |

Kuartil sebaran untuk kandidat 19 UTC: sample1 p25 0,448 m, p75 4,125 m; sample2 p25 0,512 m, p75 2,916 m. Jumlah titik sekitar 4,1 juta (sample1) dan 4,3 juta (sample2).

Matriks kandidat 19 (baris = sumbu badan dalam sumbu sensor): `[0, 0, 1]`, `[-1, 0, 0]`, `[0, -1, 0]`. Artinya:
- x badan = z sensor, yaitu sumbu putar Hesai sejajar sumbu x IMU, sehingga scan melintang jalur terbang;
- y badan = −x sensor;
- z badan (bawah) = −y sensor.

## Kesimpulan

- **`QUBE240_AXIS_MAP = AxisMap::ALL[19]`.** Ia satu-satunya kandidat dengan median sebaran di bawah 1 m pada kedua penerbangan. Runner-up lebih dari 10 kali lebih buruk: rasio 0,035 (sample1) dan 0,098 (sample2) pada tes data yang memakai subsampel stride 4. Tes `geo/tests/georef_data.rs` menjaga hasil ini dengan `AXIS_MARGIN_RATIO` = 0,3.
- **Waktu paket Hesai adalah UTC**, seperti di manual. Dengan leap 0 semua kandidat buruk (19–35 m).
- **Konvensi yang ikut teruji bersama:** frame sensor dengan X ke kanan, badan FRD, NED, Euler ZYX, dan tinggi ellipsoid. Ini bukan bukti terpisah untuk tiap konvensi: kombinasinya konsisten dengan data. Sumbu X ke kanan didukung karena frame sensor yang tercermin tidak dapat dikoreksi oleh rotasi murni mana pun.

## Yang belum teruji

- Urutan boresight `.profile` (ZYX) dan frame lever arm. Sudutnya < 1° dan lever arm < 1 m, jadi pengaruhnya di bawah daya pisah metrik ini. Pengujiannya butuh pembanding (LAS CloudStation atau GCP, langkah 2.6).
- Median sebaran sekitar 0,8–1 m masih memuat vegetasi, bangunan, dan derau trajektori EKF real-time (ekor lompatan posisi, lihat 2.3). Angka ini bukan akurasi; ia hanya pembeda kandidat.
