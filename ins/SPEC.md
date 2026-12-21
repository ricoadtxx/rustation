# SPEC: rustation-ins

## Tujuan
Menggabungkan IMU 200 Hz dengan solusi PPK menjadi trajektori teroptimasi (filter maju + smoother RTS), lalu menulis SBET dan smrmsg. Langkah 4a (ini): pembaca IMU dan filter maju. Smoother (4b) dan penulis SBET belum ada.

## API publik
- `read_imu(Read) -> Vec<ImuSample { t: GpsTime, accel, gyro }>`: semua IMU_SHORT dari `.sbg`, dipetakan ke GPST dengan jalur jam yang sama seperti `geo::trajectory_from_sbg` (satu `DeviceClock`, `ClockModel::fit`). Waktu harus naik ketat, jika tidak `InsError::ImuTime`.
- `forward(imu, pos, lever_arm_b, traj, &InsConfig) -> Forward`: filter maju error-state EKF, 15 state, loosely coupled.
  - Mekanisasi di frame ECEF: sikap (rotasi badan ke ECEF), kecepatan relatif Bumi, posisi IMU, gravitasi WGS84 dengan J2 plus rotasi Bumi (`gravity`, Groves 2013 §2.4.3).
  - Pembaruan posisi dari tiap epoch `.pos` berkualitas fix atau float: `h(x) = r_imu + C_eb * l_b`, kovarians dari sdn/sde/sdu dan sdne/sdeu/sdun (dengan batas bawah per kualitas), bentuk Joseph, gerbang chi-kuadrat 3 DOF (setelah `GATE_RESET_EPOCHS` penolakan berturut-turut, epoch berikutnya diterima tanpa gerbang dan dihitung `forced`; S tidak positif pada satu epoch dihitung ditolak). Suku silang `.pos` (`sdne`, dst.) adalah akar bertanda dari kovarians. Epoch lain dihitung dan dilewati.
  - Epoch `.pos` di antara dua sampel IMU membagi langkah, jadi pembaruan terjadi tepat di waktunya.
  - Awal: epoch fix/float pertama yang punya sampel trajektori SBG dalam ±0,5 s dan berada di rentang IMU. Sikap dari trajektori, posisi = antena - C_eb * l_b, kecepatan dari selisih posisi trajektori selama 1 s. Epoch awal tidak dihitung sebagai pembaruan.
- `Forward { nav: Vec<NavSample>, updates: Vec<UpdateRecord>, p0, stats }` (`p0` = kovarians awal untuk smoother). `nav` = keadaan setelah tiap sampel IMU. `UpdateRecord` = waktu, keadaan nominal sebelum pembaruan, P sebelum dan sesudah, Φ terakumulasi sejak pembaruan sebelumnya, koreksi `dx`, inovasi ENU, NIS (bahan smoother 4b). `Forward::mean_nis`, `innovation_rms_enu`.
- `InsConfig` (semua nilai bawaan berlabel asumsi, disetel dari NIS), `InsError`, `tolerance` (ambang terpusat).

## Invariant
- Semua perhitungan `f64`, satuan SI, waktu bertipe GPST. Derajat hanya di keluaran tes.
- Konvensi: galat = nilai benar dikurangi taksiran; `C_benar = (I + [psi]x) C_taksir` dengan `psi` di ECEF (lihat `docs/frames.md`).
- Kegagalan numerik dikembalikan sebagai `Result` dan menyebut waktunya (`BadCovariance`, `Cholesky`). Tidak ada `unwrap`/`panic` di jalur data.
- Hasil deterministik: tanpa paralelisme, urutan operasi tetap; dua run identik bit demi bit (diuji).
- `Debug` semua tipe keluaran menyembunyikan posisi.
- Φ ≈ I + F dt per langkah IMU (maks 5 ms), Q dt diagonal tanpa suku silang.

## Non-goals
- Smoother RTS dan penulis SBET (4b), pembandingan dengan CloudStation (4d).
- State tambahan (faktor skala, lever arm): hanya bila angka 4d menuntut (ADR-004 B).
- Kompensasi coning dan sculling (lihat catatan di `mech::step`): belum ada.
- Tightly coupled (v0.3).

## Rujukan
ADR-004; AGENTS.md §5, §6; `docs/frames.md`; Groves, *Principles of GNSS, Inertial, and Multisensor Integrated Navigation Systems*, 2nd ed. (2013), §2.4.3, §5.4, §14.2.
