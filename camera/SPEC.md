# SPEC: rustation-camera

## Tujuan
Menentukan waktu foto (EVENT_C → GPST + latensi), pose kamera per foto, proyeksi titik ke foto, dan warna RGB per titik, termasuk opsi ortomosaik GeoTIFF.

Langkah 6a: waktu foto, pemasangan kamera, proyeksi, dekode JPEG, dan pengukuran konvensi. Langkah 6b: pewarnaan titik. Langkah 6c: warna dari ortomosaik GeoTIFF.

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
- `Orthomosaic::open(path, epsg) -> Result<Orthomosaic, OrthoError>`, `sample(easting, northing) -> Option<[u8; 3]>`, `MAX_DECODED_BYTES`.
- `OrthoError`: `Io`, `Corrupt`, `Unsupported`, `Georeference`, `Crs { found, expected }`, `TooLarge`, `OutOfMemory`. Tanpa isi berkas selain kode EPSG, tanpa jalur.
- `CameraError`: `CountMismatch`, `BadLatency`, `NonIncreasingEvents`, `BadIntrinsics`, `Jpeg`, `PhotoRead`, `PhotoDecode`, `PhotoSize` (tiga terakhir menyebut indeks foto mulai 0 dalam urutan `sort_photos`, tidak pernah jalur).
- `tolerance`: `MIN_DEPTH_M`, dan toleransi tes.
- `examples/latency_search.rs <folder_penerbangan> <folder_kalibrasi_kamera> <folder_kalibrasi_lidar> <sbet> [pasangan]`: pengukuran konvensi; hanya mencetak angka metrik.

## Pewarnaan titik
- Untuk tiap titik, di antara semua foto penerbangan (jalur tetangga juga), dipakai foto tempat titik terproyeksi paling dekat ke pusat citra `(width/2, height/2)`, dalam piksel. Seri: indeks foto lebih kecil. Piksel terdekat; tanpa oklusi, blending, atau koreksi warna. Titik yang tidak tercakup foto mana pun: `None`.
- Titik ECEF yang diberikan pemanggil harus konsisten dengan pose foto: georeferensi sebelum koreksi tinggi strip adjustment (koreksi boresight lidar boleh sudah diterapkan). Koreksi `a + b tau + c` hanya mengubah tinggi keluaran, bukan warna.
- Pencarian: indeks petak (20 m) atas posisi horizontal kamera, satu indeks per kelas kemiringan 0,1 rad. Cincin petak dikunjungi ke luar. Kamera berjarak horizontal `d` dan paling tinggi `dh` di atas titik (minimal 0) melihatnya minimal `atan2(d, dh)` dari nadir, jadi minimal `atan2(d, dh) - kemiringan_maks` dari sumbu optik. Sudut itu memberi batas bawah jarak piksel ke pusat (tabel minimum atas semua azimut, memakai model distorsi). Pencarian berhenti bila batas bawah melebihi yang terbaik atau sudut sudah di luar citra. Tanpa anggapan tentang medan; diuji terhadap brute force pada data sintetis.
- Pemilihan foto dan dekode berjalan di beberapa utas (`std::thread`); hasil tidak bergantung pada jumlah utas atau ukuran batch. Cache LRU `CACHE_IMAGES` = 64 foto terdekode (3280 x 2464 RGB = 24 MB per foto, sekitar 1,6 GB) ditambah paling banyak 8 dekode berjalan. Ukuran dari pengukuran ([kamera.md](../docs/research/kamera.md)).
- Ukuran JPEG harus sama dengan ukuran citra kalibrasi.

## Ortomosaik
Aturan GeoTIFF mengikuti OGC GeoTIFF 1.1 (OGC 19-008r4): kelas ModelPixelScaleTag, ModelTransformationTag, GTRasterTypeGeoKey, ProjectedCRSGeoKey, dan Annex B (ruang raster, matriks dari tie point dan skala). Nomor tag sama dengan `tiff::tags::Tag`.

- Georeferensi: `ModelTransformation` (34264, rotasi dan shear boleh), atau `ModelPixelScale` (33550) dengan tie point pertama `ModelTiepoint` (33922, tidak harus di piksel 0,0): `E = X + (i - I) Sx`, `N = Y - (j - J) Sy`. (Annex B menulis `Tx = X - I/Sx`; itu salah dimensi, yang dipakai `I Sx`.) Keduanya sekaligus, atau tidak ada: galat. Matriks singular (`|det|` tidak lebih dari `tolerance::SINGULAR_REL` kali besar suku-sukunya) atau nilai tak hingga: galat.
- Skala nol atau negatif ditolak. Standar membaca `Sy` negatif sebagai raster tercermin, sedangkan GDAL secara bawaan menganggapnya utara di atas (`GTIFF_HONOUR_NEGATIVE_SCALEY`); tebakan yang salah mewarnai titik dari tempat lain.
- `GTRasterTypeGeoKey` (1025): 1 atau tidak ada = PixelIsArea (koordinat bulat = sudut piksel); 2 = PixelIsPoint (koordinat bulat = pusat piksel). Nilai lain: galat.
- `ProjectedCRSGeoKey` (3072) harus sama dengan EPSG keluaran. Tidak ada, 32767, atau kode lain: galat yang menyebut kedua kode. Tanpa reprojeksi. Satuan, datum vertikal, dan GeoKey lain tidak dibaca.
- Pencuplikan: piksel terdekat; piksel `(k, l)` mencakup `[k, k+1) x [l, l+1)` setelah geseran PixelIsPoint. Di luar raster atau tanpa data: `None`.
- Piksel: RGB atau RGBA chunky, 8 atau 16 bit tak bertanda (16 bit: byte tinggi, tanpa penskalaan), strip atau tile, tanpa kompresi, LZW, Deflate, PackBits, atau JPEG. YCbCr hanya dengan JPEG: dekoder memberi komponennya apa adanya, lalu dikonversi dengan rumus JFIF (BT.601 rentang penuh); tag `YCbCrCoefficients` dan `ReferenceBlackWhite` diabaikan. Alpha hanya sampel keempat yang dinyatakan `ExtraSamples` = 1 atau 2; alpha pada posisi lain: `Unsupported`. Sampel keempat tanpa tag `ExtraSamples` atau bernilai 0 (tak dinyatakan) bukan mask dan dibuang. Sampel tambahan yang dibuang oleh dekoder ditolak bila disertai predictor (sampel keempat tanpa tag tidak termasuk). Planar, float, bertanda, abu-abu, palet, CMYK, berkas sparse, dan predictor dengan sampel tambahan yang dibuang: `Unsupported`.
- Tanpa data: alpha 0 (alpha terasosiasi tidak dibagi balik), atau semua band warna sama dengan `GDAL_NODATA` (42113) yang berupa bilangan bulat 0..=65535 (dibandingkan sebelum pemotongan 16 ke 8 bit; pada JPEG sesudah konversi warna, sehingga galat kompresi bisa meloloskan piksel). Mask internal (IFD terpisah) tidak dibaca.
- Hanya citra pertama (resolusi penuh); overview diabaikan.
- Seluruh raster di memori, 3 byte per piksel (4 bila ada alpha atau no-data), paling banyak `MAX_DECODED_BYTES` = 4 GiB, ditambah satu strip atau tile saat membaca (juga paling banyak 4 GiB). Ukuran diperiksa sebelum alokasi (`try_reserve`); sisi paling panjang 2^20 piksel, tile 2^16. Strip atau tile JPEG paling besar 16384 piksel per sisi (batas `zune-jpeg`); lebih dari itu `Unsupported` sebelum alokasi. Ukuran frame (SOF) tiap strip atau tile JPEG harus selebar strip/tile dan setinggi antara tinggi datanya dan tinggi strip/tile (strip terakhir boleh dikodekan penuh); selain itu `Corrupt`. Pembacaan per jendela: v0.2.
- Diukur (mesin dev, release, satu utas): raster RGB 20000 x 20000 sintetis, tile 256, Deflate dengan predictor, berkas 7 MB (sangat mudah dikompresi): 3,7 sampai 4,4 s, puncak working set 1149 MB. Ortomosaik nyata belum diukur.
- Belum diuji dengan berkas dari perangkat lunak fotogrametri (tidak ada sampel); JPEG diuji hanya dengan aliran sintetis 4:2:0 (YCbCr dan RGB, dengan dan tanpa `JPEGTables`).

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
