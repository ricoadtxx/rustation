# SPEC: rustation-geo

## Tujuan
Mengubah titik sensor menjadi koordinat peta memakai trajektori dan kalibrasi, menyesuaikan antar-strip, dan mengikat ke GCP.

Langkah 2.2: tipe frame dan konvensi. Langkah 2.3 (sekarang): trajektori EKF real-time dan interpolasinya. Georeferensi, strip adjustment, CRS, dan GCP belum ada. Konvensi lengkap dan contoh numerik: [docs/frames.md](../docs/frames.md).

## API publik
- Frame (tipe kosong): `Sensor`, `Body` (FRD), `Ned`, `Ecef`.
- `Vec3<F>`: vektor f64 di frame `F`. `new`, `x`, `y`, `z`, `norm`; `+`, `-`, unary `-` hanya antar frame yang sama.
- `Rot<From, To>`: rotasi (kuaternion satuan). `Rot<B, C> * Rot<A, B> -> Rot<A, C>`, `Rot<A, B> * Vec3<A> -> Vec3<B>`, `inverse()`, `matrix()`.
  - `Rot::<Body, Ned>::from_rpy(roll, pitch, yaw)` = `Rz(yaw)·Ry(pitch)·Rx(roll)`, radian.
  - `Rot::<Sensor, Body>::mounting([roll, pitch, heading], AxisMap)` = `R_boresight · R_nominal`.
  - `Rot::<Ned, Ecef>::at(lat, lon)` (`R_ne`).
- `AxisMap`: `ALL` (24 pemetaan sumbu, det +1, urutan tetap), `from_matrix([[i8; 3]; 3]) -> Result<_, GeoError>`, `to_rot()`.
- `GeoError`: `NotSignedPermutation`, `Mirror`.
- `wgs84`: `A`, `F`, `B`, `E2`; `Geodetic { lat_rad, lon_rad, h_m }` dengan `to_ecef()`; `ecef_to_geodetic(&Vec3<Ecef>) -> Geodetic`; `ellipsoid_height(alt_msl_m, undulation_m)`.
- `sensor::hesai_point(range_m, azimuth_rad, elevation_rad) -> Vec3<Sensor>`.
- `Sample { t: GpsTime, position: Vec3<Ecef>, attitude: Rot<Body, Ned> }`; `Pose { t, position, r_ne, r_nb }`. `Debug` keduanya, dan `Trajectory`, disamarkan (hanya waktu dan jumlah).
- `Trajectory`: `from_samples(Vec<Sample>)` (waktu naik ketat, tidak kosong), `samples()`, `span()`, `pose(GpsTime) -> Option<Pose>` (linear ECEF + slerp; `None` di luar rentang atau bila dua sampel pengapit berjarak > `MAX_GAP_NS`; tepat di waktu sampel mengembalikan sampel itu).
- `trajectory_from_sbg(Read) -> Result<(Trajectory, TrajectoryReport), TrajectoryError>`: satu kali baca `.sbg`, pasangan EKF_NAV/EKF_EULER mode 4. `TrajectoryReport` berisi hitungan (`nav`, `euler`, `paired`, `dropped_mode`, `unpaired`, `accepted`) dan `FitReport` jam.
- `TrajectoryError`: `Io`, `Clock`, `NoSamples`, `NonIncreasingTime { index }`.
- `tolerance`: `MAX_GAP_NS` (50 ms), plus konstanta toleransi tes (roundtrip, rotasi, sikap, contoh).

## Invariant
- f64 dan satuan SI (radian, meter) di dalam kode. Derajat hanya di batas I/O.
- Rumus georeferensi dan konvensi sudut didokumentasikan di `docs/frames.md` dengan contoh numerik; tiap contoh punya tes.
- Konvensi berlabel status ([manual] / [T via QC prototipe] / [asumsi]); yang berlabel asumsi wajib dicek di 2.4.
- Salah frame tidak dapat dikompilasi (doc-test `compile_fail`).
- `ecef_to_geodetic` roundtrip ≤ 1e-6 m di seluruh dunia, termasuk kutub; sumbu kutub tidak menghasilkan NaN.
- Toleransi numerik terpusat di `tolerance`.
- Urutan reduksi paralel ditetapkan sehingga hasil deterministik.
- Bergantung pada `rustation-parse` dan `rustation-time` hanya untuk membaca EKF dan jam di `trajectory`; `hesai_point` menerima f64.
- Posisi penerbangan tidak pernah dicetak: `Debug` tipe trajektori disamarkan, tes data hanya mencetak hitungan dan statistik selisih.

## Non-goals
- Klasifikasi ground (v0.4+).
- Transformasi CRS sebelum ADR CRS diterima.
- Pemilihan `R_nominal` dan implementasi georeferensi (langkah 2.4).

## Rujukan
AGENTS.md §4, §6; ADR-004; ADR-006; docs/frames.md
