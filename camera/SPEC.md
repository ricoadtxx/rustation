# SPEC: rustation-camera

## Tujuan
Menentukan waktu foto (EVENT_C → GPST + latensi), pose kamera per foto, proyeksi titik ke foto, dan warna RGB per titik, termasuk opsi ortomosaik GeoTIFF.

Langkah 6a: waktu foto, pemasangan kamera, proyeksi, dekode JPEG, dan pengukuran konvensi. Langkah 6b: pewarnaan titik. Ortomosaik menyusul.

## API publik
- `photo_times(events_gpst: &[GpsTime], photo_count, latency_s) -> Result<Vec<GpsTime>, CameraError>`: foto ke-i = event ke-(i+1) + latensi (positif = foto sesudah event). Syarat: `events == photos + 1`, event naik ketat, latensi hingga. Waktu event dari `rustation_parse::summary::sbg_event_times` (pemanggil yang memutuskan bila `overflows > 0`; event yang hilang juga membuat hitungan tidak cocok).
- `DEFAULT_PHOTO_LATENCY_S` = 0,25 s.
- `Camera` (tipe frame), dipakai dengan `Vec3<Camera>` dan `Rot<Camera, Body>` dari `rustation-geo`.
- `CameraMount { r_bc, lever_b }`; `CameraMount::new(&Mounting, AxisMap, Boresight)`; `to_camera(Vec3<Ecef>, &Pose) -> Vec3<Camera>`.
- `Boresight`: `Ignored`, `Small`, `SmallNegated`, `Full`. Nilai terukur: `QUBE640_BORESIGHT` = `SmallNegated`, `QUBE640_CAMERA_AXIS_MAP` = `AxisMap::ALL[8]`.
- `CameraModel::from_calibration(&CameraCalibration, PrincipalPoint)` dan `CameraModel::new(size, focal, centre, skew, k, t)`; `project(Vec3<Camera>) -> Option<[f64; 2]>`. Terukur: `PrincipalPoint::Absolute`.
- `Image::from_jpeg(&[u8])`, `width`, `height`, `rgb`, `sample(u, v) -> Option<[u8; 3]>` (piksel terdekat).
- `CameraModel::width`, `height`: ukuran citra kalibrasi.
- `sort_photos(&mut [PathBuf])`: urut menurut angka di nama berkas (`2.jpg` sebelum `10.jpg`), lalu nama.
- `Colorizer::new(model, mount, poses: &[Option<Pose>], load)`: `poses[i]` = pose pada waktu foto ke-i (`None` bila trajektori tidak punya pose; foto itu dilewati dan dihitung). `load(i) -> io::Result<Vec<u8>>` memberi byte JPEG foto ke-i.
- `Colorizer::colors(&[Vec3<Ecef>]) -> Result<Vec<Option<[u8; 3]>>, CameraError>`, `counts() -> ColorCounts { photos, photos_without_pose, photos_used, points_colored, points_uncolored }`. `CACHE_IMAGES` = 64.
- `CameraError`: `CountMismatch`, `BadLatency`, `NonIncreasingEvents`, `BadIntrinsics`, `Jpeg`, `PhotoRead`, `PhotoDecode`, `PhotoSize` (tiga terakhir menyebut indeks foto mulai 0 dalam urutan `sort_photos`, tidak pernah jalur).
- `tolerance`: `MIN_DEPTH_M`, dan toleransi tes.
- `examples/latency_search.rs <folder_penerbangan> <folder_kalibrasi_kamera> <folder_kalibrasi_lidar> <sbet> [pasangan]`: pengukuran konvensi; hanya mencetak angka metrik.

## Pewarnaan titik
- Untuk tiap titik, di antara semua foto penerbangan (jalur tetangga juga), dipakai foto tempat titik terproyeksi paling dekat ke pusat citra `(width/2, height/2)`, dalam piksel. Seri: indeks foto lebih kecil. Piksel terdekat; tanpa oklusi, blending, atau koreksi warna. Titik yang tidak tercakup foto mana pun: `None`.
- Titik ECEF yang diberikan pemanggil harus konsisten dengan pose foto: georeferensi sebelum koreksi tinggi strip adjustment (koreksi boresight lidar boleh sudah diterapkan). Koreksi `a + b tau + c` hanya mengubah tinggi keluaran, bukan warna.
- Pencarian: indeks petak (20 m) atas posisi horizontal kamera, satu indeks per kelas kemiringan 0,1 rad. Cincin petak dikunjungi ke luar. Kamera berjarak horizontal `d` dan paling tinggi `dh` di atas titik (minimal 0) melihatnya minimal `atan2(d, dh)` dari nadir, jadi minimal `atan2(d, dh) - kemiringan_maks` dari sumbu optik. Sudut itu memberi batas bawah jarak piksel ke pusat (tabel minimum atas semua azimut, memakai model distorsi). Pencarian berhenti bila batas bawah melebihi yang terbaik atau sudut sudah di luar citra. Tanpa anggapan tentang medan; diuji terhadap brute force pada data sintetis.
- Pemilihan foto dan dekode berjalan di beberapa utas (`std::thread`); hasil tidak bergantung pada jumlah utas atau ukuran batch. Cache LRU `CACHE_IMAGES` = 64 foto terdekode (3280 x 2464 RGB = 24 MB per foto, sekitar 1,6 GB) ditambah paling banyak 8 dekode berjalan. Ukuran dari pengukuran ([kamera.md](../docs/research/kamera.md)).
- Ukuran JPEG harus sama dengan ukuran citra kalibrasi.

## Invariant
- Latensi foto, pasangan foto↔EVENT_C, dan konvensi pemasangan diukur pada lebih dari satu penerbangan sebelum dijadikan default ([kamera.md](../docs/research/kamera.md)).
- Frame dan rumus: [frames.md](../docs/frames.md) bagian Kamera.
- `project` hanya mengembalikan piksel di dalam citra; titik di belakang kamera atau di luar radius lipatan distorsi menjadi `None`.
- Data sensitif: `Debug` kalibrasi, pemasangan, dan model disamarkan; galat tanpa nilai, posisi, atau jalur berkas.
- Kalibrasi kamera bisa ditimpa pengaturan pengguna dan tercatat di laporan (`--overrides` dan `--camera-calib` pada `rustation process --color`).

## Non-goals
- Oklusi, blending, dan koreksi warna (v0.2).

## Rujukan
ROADMAP.md v0.1 langkah 6; `docs/research/prototipe-pelajaran.md`; [ADR-012](../docs/adr/ADR-012-jpeg.md)
