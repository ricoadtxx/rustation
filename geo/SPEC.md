# SPEC: rustation-geo

## Tujuan
Mengubah titik sensor menjadi koordinat peta memakai trajektori dan kalibrasi, menyesuaikan antar-strip, dan mengikat ke GCP.

Langkah 2.2: tipe frame dan konvensi. Langkah 2.3: trajektori EKF real-time dan interpolasinya. Langkah 2.4a: georeferensi titik lidar dan alat QC untuk memilih `R_nominal`. Langkah 2.4b (sekarang): proyeksi UTM. Langkah 5a: GCP (`gcp`). Langkah 5b: pengukuran misadjustment antar-strip (`strips`). Strip adjustment (koreksi) belum ada. Konvensi lengkap dan contoh numerik: [docs/frames.md](../docs/frames.md).

## API publik
- Frame (tipe kosong): `Sensor`, `Body` (FRD), `Ned`, `Ecef`.
- `Vec3<F>`: vektor f64 di frame `F`. `new`, `x`, `y`, `z`, `norm`; `+`, `-`, unary `-` hanya antar frame yang sama.
- `Rot<From, To>`: rotasi (kuaternion satuan). `Rot<B, C> * Rot<A, B> -> Rot<A, C>`, `Rot<A, B> * Vec3<A> -> Vec3<B>`, `inverse()`, `matrix()`.
  - `Rot::<Body, Ned>::from_rpy(roll, pitch, yaw)` = `Rz(yaw)·Ry(pitch)·Rx(roll)`, radian.
  - `Rot::<Sensor, Body>::mounting([roll, pitch, heading], AxisMap)` = `R_boresight · R_nominal`.
  - `Rot::<Ned, Ecef>::at(lat, lon)` (`R_ne`).
- `AxisMap`: `ALL` (24 pemetaan sumbu, det +1, urutan tetap), `from_matrix([[i8; 3]; 3]) -> Result<_, GeoError>`, `to_rot()`.
- `GeoError`: `NotSignedPermutation`, `Mirror`, `BadUtmZone(u8)`.
- `wgs84`: `A`, `F`, `B`, `E2`; `Geodetic { lat_rad, lon_rad, h_m }` dengan `to_ecef()`; `ecef_to_geodetic(&Vec3<Ecef>) -> Geodetic`; `ellipsoid_height(alt_msl_m, undulation_m)`.
- `sensor::hesai_point(range_m, azimuth_rad, elevation_rad) -> Vec3<Sensor>`.
- `Sample { t: GpsTime, position: Vec3<Ecef>, attitude: Rot<Body, Ned> }`; `Pose { t, position, r_ne, r_nb }`. `Debug` keduanya, dan `Trajectory`, disamarkan (hanya waktu dan jumlah).
- `Trajectory`: `from_samples(Vec<Sample>)` (waktu naik ketat, tidak kosong), `samples()`, `span()`, `pose(GpsTime) -> Option<Pose>` (linear ECEF + slerp; `None` di luar rentang atau bila dua sampel pengapit berjarak > `MAX_GAP_NS`; tepat di waktu sampel mengembalikan sampel itu).
- `trajectory_from_sbg(Read) -> Result<(Trajectory, TrajectoryReport), TrajectoryError>`: satu kali baca `.sbg`, pasangan EKF_NAV/EKF_EULER mode 4. `TrajectoryReport` berisi hitungan (`nav`, `euler`, `paired`, `dropped_mode`, `unpaired`, `accepted`) dan `FitReport` jam.
- `TrajectoryError`: `Io`, `Clock`, `NoSamples`, `NonIncreasingTime { index }`.
- `LidarMount { r_bs: Rot<Sensor, Body>, lever_b: Vec3<Body> }`; `LidarMount::new(&Mounting, AxisMap)`. `Debug` disamarkan.
- `georeference(Vec3<Sensor>, &Pose, &LidarMount) -> Vec3<Ecef>` = `r_e + R_ne·R_nb·(R_bs·p_s + l_b)`.
- `Georeferencer::new(&Trajectory, &LidarCalibration, AxisMap) -> Option<_>` (32 mounting per channel menurut set terpilih); `point(&LidarReturn) -> Option<Vec3<Ecef>>` (`None` di luar trajektori atau di celah); `scan_angle_rad(&LidarReturn) -> Option<f64>`: sudut lintas-jalur arah return di frame body (FRD): 0 lurus ke bawah (sumbu z body), positif ke arah +y body (kanan), rentang [-pi, pi]; hanya arah (tanpa lever arm dan pose); `None` untuk kanal di luar 1..=32. `Debug` disamarkan.
- `LocalNed::new(&Pose)`: bidang singgung lokal untuk QC (bukan CRS). `to_ned`, `to_ecef`.
- `QUBE640_AXIS_MAP`: `AxisMap` Qube 640 = `AxisMap::ALL[19]`, diukur dengan `examples/axis_search.rs` ([georef-axis.md](../docs/research/georef-axis.md)).
- `qc::spread_metric(&[Vec3<Ned>]) -> Option<Spread>`: sebaran vertikal (p90 - p10 komponen down) per sel 1 m, median atas sel dengan >= 10 titik; alat peringkat hipotesis, bukan angka akurasi.
- `examples/axis_search.rs <folder_penerbangan> <folder_kalibrasi_lidar> [stride] [radius_m]`: menyaring `AxisMap::ALL` secara fisik dan mencetak tabel sebaran per kandidat dan hipotesis waktu (UTC atau GPST). Hanya angka metrik yang dicetak.
- `survey_lines(&Trajectory) -> Vec<SurveyLine { t0, t1 }>`: jalur terbang dari trajektori EKF, satu kali lewat. Kecepatan di sampel i = selisih posisi ke sampel pertama >= 1 s kemudian, diputar ke NED (`R_ne` di sampel i); arah = `atan2(v_e, v_n)` (dari utara ke timur), laju = `hypot(v_n, v_e)`. Jalur mulai saat laju >= `LINE_MIN_SPEED_MPS` dan berakhir saat laju lebih rendah, saat sudut antara arah sekarang dan arah rata-rata jalur (jumlah vektor arah satuan, dibandingkan dengan `atan2(cross, dot)`) > `LINE_HEADING_RAD`, atau saat ada celah > `MAX_GAP_NS`. Setelah putus karena arah, jalur berikutnya mulai di sampel yang sama. Segmen < `LINE_MIN_DURATION_S` dibuang. Lalu hanya segmen yang sejajar sumbu utama penerbangan (selisih aksial ≤ `LINE_PARALLEL_RAD`, 5 derajat; bolak-balik dihitung sejajar) yang menjadi jalur survei. Sumbu utama = arah segmen yang segmen sejajarnya memuat waktu terbang terbanyak (modus, seri ke yang paling awal), sehingga transit, belokan, dan jalur silang terbuang. Satu sumbu per penerbangan: blok kedua dengan sudut lain ikut terbuang (sample1: 14 jalur, cocok dengan rencana terbang; sample2: 16 jalur blok timur-barat). `t1` = waktu sampel terakhir yang punya kecepatan (detik terakhir trajektori tidak punya kecepatan maju, jadi jalur di ujung berakhir hingga 1 s lebih awal). `Debug` hanya menampilkan waktu.
- `Gcp { easting_m, northing_m, h_m }` (`Debug` disamarkan); `read_gcp(&str) -> Result<Vec<Gcp>, GcpError>`: header `ID X Y Z` (tidak peka huruf besar), pemisah spasi apa pun, titik desimal, baris kosong dilewati, ID diabaikan; `GcpError` (`BadHeader`, `BadColumns { line }`, `BadNumber { line }`, `Empty`) hanya memuat nomor baris. `GcpTally::new(&[Gcp], radius_m)`, `add(easting, northing, z, line: u16)`, `finish() -> Vec<GcpResidual { index, points, dz_median_m: Option<f64>, per_line: Vec<(u16, usize, f64)> }>`: dz = z - h GCP untuk titik dalam radius horizontal; median (urut `total_cmp`) hanya bila titik >= `GCP_MIN_POINTS`; `per_line` hanya jalur dengan >= `GCP_MIN_POINTS`, urut nomor jalur.
- `StripTally::new(cell_m)`, `add(easting, northing, z, line: u16)` (jalur 0 diabaikan), `finish() -> StripReport { pairs, mean_abs_m, std_abs_m, rmse_m: Option<f64> (None bila pasangan 0), per_line: Vec<(u16, usize, f64)> }`: per (sel, jalur) akumulator Welford; sel sah bila titik >= `STRIP_MIN_POINTS` dan simpangan baku sampel <= `STRIP_MAX_CELL_STD_M`; untuk tiap sel dan tiap pasangan jalur sah dz = rata-rata a - rata-rata b. Sel diurutkan sebelum penjumlahan, hasil identik bit per bit. `per_line` = (jalur, pasangan yang melibatkannya, RMSE dz), urut nomor jalur.
- `Utm { zone, south }`: UTM WGS84 (deret Krueger orde 6, Karney 2011; k0 0,9996, FE 500000, FN 0 atau 10000000 di selatan). `new(zone 1..=60, south) -> Result<_, GeoError>`, `for_geodetic(&Geodetic)` (zona dari bujur, `south` dari tanda lintang; satu zona per penerbangan, dipilih dari titik tengah), `zone()`, `south()`, `forward(&Geodetic) -> UtmPoint`, `inverse(&UtmPoint) -> Geodetic`, `epsg()` (326xx/327xx), `wkt()` (OGC WKT 1 untuk header LAS). Tinggi elipsoid diteruskan tanpa diubah. Tanpa pengecualian zona Norwegia/Svalbard. Akurasi diuji untuk titik dalam 10° dari meridian tengah; zona pilihan pemanggil yang jauh dari titik tidak dicek (deret Krüger akurat sampai sekitar 3900 km dari meridian tengah).
- `UtmPoint { easting_m, northing_m, h_m }`.
- `tolerance`: `TM_M` (galat TM maju/balik terhadap TMcoords Karney dan roundtrip, 1e-6 m), `TM_SCALE_REL`, `NEWTON_REL`, `PUBLISHED_MM` (tes), `MAX_GAP_NS` (50 ms), `QC_CELL_M`, `QC_MIN_CELL_POINTS`, `LINE_MIN_SPEED_MPS` (3 m/s), `LINE_HEADING_RAD` (10 derajat), `LINE_MIN_DURATION_S` (20 s), `LINE_PARALLEL_RAD` (5 derajat), `GCP_RADIUS_M` (0,5 m, asumsi), `GCP_MIN_POINTS` (5, asumsi), `STRIP_CELL_M` (1 m, asumsi), `STRIP_MIN_POINTS` (5, asumsi), `STRIP_MAX_CELL_STD_M` (0,10 m, asumsi), plus konstanta toleransi tes (roundtrip, rotasi, sikap, contoh).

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
- CRS selain UTM WGS84 ([ADR-011](../docs/adr/ADR-011-crs.md)), geoid dan tinggi ortometrik.
- Strip adjustment (langkah berikutnya); penyesuaian terhadap GCP juga belum ada, hanya pengukuran residual.

## Rujukan
AGENTS.md §4, §6; ADR-004; ADR-006; docs/frames.md
