# SPEC: rustation-ins

## Tujuan
Menggabungkan IMU 200 Hz dengan solusi PPK menjadi trajektori teroptimasi (filter maju + smoother RTS), lalu menulis SBET dan smrmsg. Langkah 4a: pembaca IMU dan filter maju. Langkah 4b: smoother RTS. Langkah 4c (ini): penulis SBET dan smrmsg.

## API publik
- `read_imu(Read) -> Vec<ImuSample { t: GpsTime, accel, gyro }>`: semua IMU_SHORT dari `.sbg`, dipetakan ke GPST dengan jalur jam yang sama seperti `geo::trajectory_from_sbg` (satu `DeviceClock`, `ClockModel::fit`). Waktu harus naik ketat, jika tidak `InsError::ImuTime`.
- `forward(imu, pos, lever_arm_b, traj, &InsConfig) -> Forward`: filter maju error-state EKF, 15 state, loosely coupled.
  - Mekanisasi di frame ECEF: sikap (rotasi badan ke ECEF), kecepatan relatif Bumi, posisi IMU, gravitasi WGS84 dengan J2 plus rotasi Bumi (`gravity`, Groves 2013 §2.4.3).
  - Pembaruan posisi dari tiap epoch `.pos` berkualitas fix atau float: `h(x) = r_imu + C_eb * l_b`, kovarians dari sdn/sde/sdu dan sdne/sdeu/sdun (dengan batas bawah per kualitas), bentuk Joseph, gerbang chi-kuadrat 3 DOF (setelah `GATE_RESET_EPOCHS` penolakan berturut-turut, epoch berikutnya diterima tanpa gerbang dan dihitung `forced`; S tidak positif pada satu epoch dihitung ditolak). Suku silang `.pos` (`sdne`, dst.) adalah akar bertanda dari kovarians. Epoch lain dihitung dan dilewati.
  - Epoch `.pos` di antara dua sampel IMU membagi langkah, jadi pembaruan terjadi tepat di waktunya.
  - Awal: epoch fix/float pertama yang punya sampel trajektori SBG dalam ±0,5 s dan berada di rentang IMU. Sikap dari trajektori, posisi = antena - C_eb * l_b, kecepatan dari selisih posisi trajektori selama 1 s. Epoch awal tidak dihitung sebagai pembaruan.
- `Forward { nav: Vec<NavSample>, updates: Vec<UpdateRecord> (pembaruan dan node periodik `RecordKind::Node` tiap `RTS_NODE_S` = 0,2 s tanpa pembaruan; `dx = 0`, innovasi dan NIS `None`; tidak masuk `stats`), p0, stats }` (`p0` = kovarians awal untuk smoother). `nav` = keadaan setelah tiap sampel IMU. `UpdateRecord` = waktu, keadaan nominal sebelum pembaruan, P sebelum dan sesudah, Φ terakumulasi sejak pembaruan sebelumnya, koreksi `dx`, inovasi ENU, NIS (bahan smoother 4b). `Forward::mean_nis`, `innovation_rms_enu`.
- `smooth(&Forward) -> Result<Smoothed, InsError>`: RTS atas epoch pembaruan, bentuk error-state (turunan di doc modul dan `docs/frames.md`): `A_k = P_k+ Φᵀ (P_{k+1}-)⁻¹` (Cholesky; gagal = `InsError::Cholesky` dengan waktu epoch), `s_N = 0`, `s_k = A_k (s_{k+1} + dx_{k+1})`, `P_k^s = P_k+ + A_k (P_{k+1}^s − P_{k+1}-) A_kᵀ`. Koreksi pada laju IMU diinterpolasi linear antar catatan, paling jauh 0,2 s (shortcut); sampel sebelum epoch pertama memakai `s_0 + dx_0`, sampel dari epoch terakhir tidak berubah.
- `Smoothed { nav, epochs: Vec<SmoothEpoch { t, s, p, sigma }>, separation }`. `Sigma` = sd posisi dan kecepatan NED, roll/pitch/heading (rad), dari `P^s` diputar ke NED. `Separation` = median, RMS, maks selisih maju-vs-terhaluskan (horizontal, vertikal, roll/pitch/heading).
- `write_sbet(w, &Smoothed, imu) -> usize`: SBET pada laju IMU (17 `f64` little-endian, 136 byte per record; waktu detik minggu GPS, lintang/bujur rad, tinggi ellipsoid, kecepatan NED, roll/pitch/heading rad, wander 0, percepatan dan laju sudut badan dikurangi bias). Titik acuan = IMU. `imu` harus punya sampel pada waktu tiap sampel terhaluskan (`ImuMismatch`); melewati batas minggu GPS = `WeekCrossing`. `write_smrmsg(w, &Smoothed)`: 10 `f64` (80 byte) per record smoother: waktu, sigma posisi NED (m), kecepatan NED (m/s), roll/pitch/heading (menit busur). `read_sbet`/`read_smrmsg`: pembaca minimal. `sbet_trajectory(&[SbetRecord], near) -> Trajectory` (galat `SbetTrajectoryError`): waktu SBET adalah detik minggu GPS, minggunya dipilih agar record pertama paling dekat dengan `near` (awal trajektori `.sbg`); dipakai `process --trajectory` dan GUI. Format, sumber, dan butir asumsi: `docs/research/sbet.md`.
- `InsConfig` (semua nilai bawaan berlabel asumsi, disetel dari NIS), `InsError`, `tolerance` (ambang terpusat).

## Invariant
- Semua perhitungan `f64`, satuan SI, waktu bertipe GPST. Derajat hanya di keluaran tes.
- Konvensi: galat = nilai benar dikurangi taksiran; `C_benar = (I + [psi]x) C_taksir` dengan `psi` di ECEF (lihat `docs/frames.md`).
- Kegagalan numerik dikembalikan sebagai `Result` dan menyebut waktunya (`BadCovariance`, `Cholesky`). Tidak ada `unwrap`/`panic` di jalur data.
- Smoother: `P^s` simetris dan tidak lebih besar dari `P+` (jejak, diuji); tanpa pembaruan atau satu pembaruan tidak gagal; tidak ada `unwrap`/`panic`.
- Hasil deterministik: tanpa paralelisme, urutan operasi tetap; dua run identik bit demi bit (diuji).
- `Debug` semua tipe keluaran menyembunyikan posisi.
- Φ ≈ I + F dt per langkah IMU (maks 5 ms), Q dt diagonal tanpa suku silang.

## Non-goals
- Pembandingan per epoch dengan SBET vendor (berkasnya belum ada); perbandingan berbasis laporan ada di `docs/research/sbet.md`.
- State tambahan (faktor skala, lever arm): hanya bila angka 4d menuntut (ADR-004 B).
- Kompensasi coning dan sculling (lihat catatan di `mech::step`): belum ada.
- Tightly coupled (v0.3).

## Rujukan
ADR-004; AGENTS.md §5, §6; `docs/frames.md`; Groves, *Principles of GNSS, Inertial, and Multisensor Integrated Navigation Systems*, 2nd ed. (2013), §2.4.3, §5.4, §14.2, §14.3 (RTS).
