# SPEC: rustation-camera

## Tujuan
Menentukan waktu foto (EVENT_C → GPST + latensi), pose kamera per foto, proyeksi titik ke foto, dan warna RGB per titik, termasuk opsi ortomosaik GeoTIFF.

Langkah 6a (sekarang): waktu foto, pemasangan kamera, proyeksi, dekode JPEG, dan pengukuran konvensi. Pewarnaan titik dan ortomosaik menyusul.

## API publik
- `photo_times(events_gpst: &[GpsTime], photo_count, latency_s) -> Result<Vec<GpsTime>, CameraError>`: foto ke-i = event ke-(i+1) + latensi (positif = foto sesudah event). Syarat: `events == photos + 1`, event naik ketat, latensi hingga. Waktu event dari `rustation_parse::summary::sbg_event_times` (pemanggil yang memutuskan bila `overflows > 0`; event yang hilang juga membuat hitungan tidak cocok).
- `DEFAULT_PHOTO_LATENCY_S` = 0,25 s.
- `Camera` (tipe frame), dipakai dengan `Vec3<Camera>` dan `Rot<Camera, Body>` dari `rustation-geo`.
- `CameraMount { r_bc, lever_b }`; `CameraMount::new(&Mounting, AxisMap, Boresight)`; `to_camera(Vec3<Ecef>, &Pose) -> Vec3<Camera>`.
- `Boresight`: `Ignored`, `Small`, `SmallNegated`, `Full`. Nilai terukur: `QUBE640_BORESIGHT` = `SmallNegated`, `QUBE640_CAMERA_AXIS_MAP` = `AxisMap::ALL[8]`.
- `CameraModel::from_calibration(&CameraCalibration, PrincipalPoint)` dan `CameraModel::new(size, focal, centre, skew, k, t)`; `project(Vec3<Camera>) -> Option<[f64; 2]>`. Terukur: `PrincipalPoint::Absolute`.
- `Image::from_jpeg(&[u8])`, `width`, `height`, `rgb`, `sample(u, v) -> Option<[u8; 3]>` (piksel terdekat).
- `CameraError`: `CountMismatch`, `BadLatency`, `NonIncreasingEvents`, `BadIntrinsics`, `Jpeg`.
- `tolerance`: `MIN_DEPTH_M`, dan toleransi tes.
- `examples/latency_search.rs <folder_penerbangan> <folder_kalibrasi_kamera> <folder_kalibrasi_lidar> <sbet> [pasangan]`: pengukuran konvensi; hanya mencetak angka metrik.

## Invariant
- Latensi foto, pasangan foto↔EVENT_C, dan konvensi pemasangan diukur pada lebih dari satu penerbangan sebelum dijadikan default ([kamera.md](../docs/research/kamera.md)).
- Frame dan rumus: [frames.md](../docs/frames.md) bagian Kamera.
- `project` hanya mengembalikan piksel di dalam citra; titik di belakang kamera atau di luar radius lipatan distorsi menjadi `None`.
- Data sensitif: `Debug` kalibrasi, pemasangan, dan model disamarkan; galat tanpa nilai, posisi, atau jalur berkas.
- Kalibrasi kamera bisa ditimpa pengaturan pengguna dan tercatat di laporan (penerapan di CLI menyusul).

## Non-goals
- Oklusi, blending, dan koreksi warna (v0.2).

## Rujukan
ROADMAP.md v0.1 langkah 6; `docs/research/prototipe-pelajaran.md`; [ADR-012](../docs/adr/ADR-012-jpeg.md)
