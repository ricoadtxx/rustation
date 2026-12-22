# SPEC: rustation-parse

## Tujuan
Membaca `.sbg` (frame sbgECom), `.hesai` (header YellowScan + paket Hesai XT32M2X), `.ys` (TLV + salinan sbgECom), serta berkas kalibrasi `.profile` dan `.camera`, lalu mengubahnya menjadi tipe bertipe dengan satuan SI.

## API publik
Modul `rustation_parse::sbg` (berkas `.sbg`, frame sbgECom). Little-endian; semua nilai fisik `f64`, satuan SI, sudut dalam radian.

- `crc16(&[u8]) -> u16`: CRC-16 sbgECom (polinomial refleksi 0x8408, awal 0, tanpa xor akhir) atas MSG sampai akhir DATA.
- `Frame { offset, class, msg, payload }`: satu frame valid (`FF 5A MSG CLASS LEN16 DATA CRC16 33`, LEN <= 4086). `offset` adalah posisi byte sync pertama; `is_extended()` benar bila bit 7 class diset.
- `FrameReader<R: Read>`: `new`, `next_frame() -> Result<Option<Frame>, SbgError>`, `stats() -> &ReadStats`, dan `Iterator<Item = Result<Frame, SbgError>>` (berhenti setelah galat pertama). Membaca streaming dengan buffer terbatas. Panjang salah, CRC salah, atau ETX salah dihitung lalu pembaca maju satu byte (resync).
- `ReadStats`: `valid_frames`, `valid_bytes`, `skipped_bytes`, `crc_failures`, `etx_failures`, `bad_length`, `truncated`, `extended`. Setelah pembacaan sampai EOF, `valid_bytes + skipped_bytes` = jumlah byte masukan. Bila terjadi galat I/O, byte yang masih di buffer belum dihitung.
- `DeviceTimeUs(u32)`: waktu perangkat, mikrodetik sejak daya menyala (melilit pada 2^32, sekitar 71,6 menit). Didefinisikan di `rustation-time` dan di-reexport di sini. Tidak punya urutan (`Ord`); selisih dihitung dengan `wrapping_sub`. Konversi ke GPST lewat `rustation_time::ClockModel`.
- `UtcTime::is_time_reference() -> bool`: benar bila status jam (bit 1-4) = 3, UTC akurat (bit 5), dan status UTC (bit 6-9) = 2. `UtcTime::tie_point(device_us: u64) -> TiePoint`: titik ikat untuk `ClockModel::fit` (cek `is_time_reference` lebih dulu; `device_us` hasil `DeviceClock::unwrap`).
- `EventC::event_offsets_us()`: iterator offset event dalam mikrodetik terhadap `time`: 0 untuk event pertama, lalu `time_offsets_us[i]` yang bit valid-nya (status bit 1+i) diset. Bit 0 adalah overflow, bukan offset; bila diset, ada event yang hilang dan daftar ini tidak lengkap.
- `decode(&Frame) -> Result<Message, DecodeError>`: hanya frame class 0 non-extended yang menjadi pesan bertipe; selain itu `Message::Other { class, msg }`. Konstanta `MAX_PAYLOAD` (4086) dan `MSG_*` (id pesan) ikut diekspor.

| Pesan (id) | Panjang payload | Isi |
|---|---|---|
| `UtcTime` (2) | 33 | waktu UTC, `gps_tow_ms`, status dan galat jam |
| `EkfEuler` (6) | 32 atau 40 | roll/pitch/yaw dan simpangan baku (rad), status solusi |
| `EkfNav` (8) | 72 | kecepatan NED (m/s), lintang/bujur (rad), tinggi MSL, undulasi, simpangan baku posisi (m) |
| `EventC` (26) | 14 | waktu, status, empat offset waktu (us) |
| `Gps1Raw` (31) | bebas | potongan aliran byte penerima GNSS, apa adanya |
| `ImuShort` (44) | 32 | percepatan (m/s^2), laju sudut (rad/s), suhu (C), `high_scale_gyro` |

Catatan: EKF_EULER berukuran 32 B pada firmware Qube 640 (terukur) dan 40 B menurut dokumentasi v6.1 (8 byte terakhir deklinasi/inklinasi magnetik); keduanya diterima, 8 byte tambahan diabaikan. Skala gyro IMU_SHORT berubah bila bit status 10 diset.

Galat: `SbgError::Io { offset, source }` untuk kegagalan baca; `DecodeError { msg, offset, expected, got }` untuk panjang payload yang tidak cocok dengan layout (tidak pernah panic).

Modul `rustation_parse::hesai` (berkas `.hesai`: header YellowScan 389 B lalu paket XT32M2X 820 B tanpa sisa; format di `docs/research/hesai.md`). Keluaran polar di frame sensor; Kartesius dan konvensi frame diputuskan di `geo`.

- Konstanta `HEADER_LEN` (389), `PACKET_LEN` (820), `DEFAULT_MIN_RANGE_M` (0,5; jarak ukur minimum manual), `CHANNELS` (32), `BLOCKS` (6).
- `AngleTable`: elevasi dan offset azimut per channel (milidrajat dari header byte 133..389). `new(elevation_mdeg, azimuth_offset_mdeg)`, `elevation_rad(ch)` dan `azimuth_offset_rad(ch)` (channel 1..=32, `None` di luar itu). `Debug` disamarkan (`AngleTable { .. }`): kalibrasi per unit bersifat sensitif.
- `Packet::parse(&[u8], offset: u64) -> Result<Packet, PacketError>`: memvalidasi panjang 820, SOP `EE FF`, versi 6.1, 32 channel, 6 blok, satuan jarak 5 mm, mode return dikenal, pecahan detik <= 999 999 us. `Packet { offset, return_mode, motor_rpm, utc: UtcDateTime, udp_seq, blocks: [Block; 6] }`, `Block { azimuth_cdeg, channels: [Channel; 32] }`, `Channel { distance_raw, reflectivity }`. Tanggal paket (tahun = byte + 1900) diperlakukan sebagai UTC.
- `ReturnMode` (7 mode: 0x33, 0x37, 0x38, 0x39, 0x3B, 0x3C, 0x3D): `from_code`, `code`, `blocks_per_group()` (1, 2, atau 3 blok berazimut sama per firing), `block_kind(i) -> Option<ReturnKind>` (First, Last, Strongest).
- `HesaiReader<R: Read>`: `new` (galat `ShortHeader` bila < 389 B), `angles()`, `next_packet() -> Result<Option<Packet>, HesaiError>`, `stats() -> &ReadStats`, dan `Iterator` (berhenti setelah galat pertama). Streaming. Stride tetap 820, jadi paket rusak dihitung (`bad_packets`) lalu dilewati tanpa resync; ekor terpotong masuk `truncated_bytes`.
- `ReadStats { packets, bad_packets, truncated_bytes, seq_gaps, seq_lost }`. Urutan UDP antar paket valid: selisih melilit (u32) sebagai bilangan bertanda; 1 normal; d > 1 menambah satu `seq_gaps` dan d - 1 ke `seq_lost`; 0 atau mundur menambah `seq_gaps` saja.
- `Packet::returns(&AngleTable, leap_seconds, min_range_m) -> Result<Vec<LidarReturn>, PacketError>` (galat hanya bila tanggal paket bukan UTC valid). Per grup firing per channel: buang jarak 0; gabungkan jarak mentah yang sama persis (label First/Last/Strongest di-OR, reflektivitas maksimum); buang < `min_range_m`; urutkan menurut jarak; `return_number` 1..k, `number_of_returns` k. Urutan keluaran: grup firing, channel, `return_number`.
- `LidarReturn { time: GpsTime, range_m, azimuth_rad ([0, 2pi)), elevation_rad, reflectivity, channel (1..=32), return_number, number_of_returns, first, last, strongest }`.
  - Waktu = `GpsTime::from_utc(utc, leap)` + awal blok + offset channel. Awal blok: single `-50 x (5 - i)` us untuk blok i; dual `-50 x (2 - i/2)`; triple `-50 x (1 - i/3)`. Offset channel `6,0 + 2,888 x ((n - 1) mod 16)` us, dihitung dalam nanodetik bilangan bulat. Satuan us pada tabel manual adalah asumsi.
  - Azimut = azimut blok + offset channel + rpm x 6 deg/s x offset channel. Arah putar (azimut naik) terbukti pada kedua penerbangan sampel. Derajat dikonversi ke radian di batas ini saja.
  - `leap_seconds` (GPST - UTC) diambil dari `ClockModel::report()` milik `.sbg` penerbangan yang sama.
- Galat: `HesaiError::{Io { offset, source }, ShortHeader { len }}`, `PacketError { offset, reason }`; keduanya `Display` + `Error`.

Modul `rustation_parse::ys` (berkas `.ys`: pembuka `YS-FILE\0` + versi u16, header TLV, lalu salinan aliran sbgECom; format di `docs/research/ys.md`). Hanya header yang dibaca.

- `MAGIC`, `GNSS_LEVER_ARM_TAG` (0x0C).
- `YsHeader::parse(&[u8]) -> Result<YsHeader, YsError>` atas awal berkas (pemanggil membaca <= 64 KiB). Record `00 | tag | len u16 | nilai` dibaca selama byte berikutnya 0x00; byte pertama yang bukan 0x00 (atau akhir masukan) menjadi `body_offset`. Aturan ini mengandaikan body tidak diawali 0x00; pada data uji body selalu diawali record `01 07`. Record terpotong, magic salah, tag 0x0C ganda, atau tag 0x0C yang bukan 48 B dengan tiga f64 pertama finit menghasilkan galat.
- `YsHeader { version, tags: Vec<(u8, u16)>, gnss_lever_arm: Option<GnssLeverArm>, body_offset }`. `tags` hanya inventaris (tag, panjang); nilai teks tidak diekspos.
- `GnssLeverArm { xyz_m: [f64; 3] }`: tiga f64 pertama tag 0x0C, meter. Frame diasumsikan mengikuti `leverArmPrimary` SBG (badan IMU), dikonfirmasi di langkah INS. Tiga sudut sesudahnya tidak diekspos.
- `YsError { offset, reason }`, `Display` + `Error`; `reason` tidak pernah memuat nilai header.
- Body: pemanggil seek ke `body_offset` lalu memakai `sbg::FrameReader`. Record `01 07` (10 B) terhitung byte terlewat.

Modul `rustation_parse::calib` (kalibrasi YellowScan: `.profile` LiDAR dan `.camera`, keduanya YAML, serta berkas penimpaan pengguna; struktur kunci di `docs/research/calib.md`). Berkas dibaca pemanggil menjadi string; parser memakai `yaml-rust2` (ADR-010).

- `Mounting { boresight_rad: [f64; 3], lever_arm_m: [f64; 3] }`: boresight `[roll, pitch, heading]` dalam radian (berkas: derajat), lever arm `[x, y, z]` dalam meter. Urutan rotasi diputuskan di `geo`, bukan di sini.
- `LidarSet::{Global, PerBeam}` dan `LidarCalibration { selected, global, per_beam: [Mounting; 32] }`. `LidarCalibration::from_yaml(&str)` mewajibkan `calibration.selected` (`mounting-parameters` atau `mounting-parameters-per-beam`, nilai lain galat), set global, dan 32 beam berkunci 0..=31. `mounting_for_channel(ch)` memetakan channel Hesai 1..=32 ke beam `ch - 1` menurut `selected`; di luar 1..=32 hasilnya `None`.
- `CameraCalibration { width, height, intrinsics: RadialTangential, mounting, time_offset }` dan `CameraCalibration::from_yaml(&str) -> Result<Vec<_>, _>` (semua entri `cameras`). `camera-model-type` harus `RadialTangential`; lebar dan tinggi bilangan bulat positif. Intrinsik (`f, px, py, s, a, k1, k2, k3, t1, t2`) dan `time_offset` disimpan apa adanya; satuannya belum terkonfirmasi.
- `Overrides::from_yaml(&str)` memvalidasi seluruh dokumen penimpaan (kunci puncak `lidar:` dan `camera:`, subpohon seperti berkas vendor, kamera berkunci indeks). Kunci tidak dikenal, kunci metadata, bentuk salah, dan angka tidak finit adalah galat; masukan kosong berarti tanpa perubahan. `apply_lidar(&mut LidarCalibration)` dan `apply_cameras(&mut [CameraCalibration])` hanya mengganti kunci yang ditulis (satuan sama dengan berkas vendor). `apply_cameras` memeriksa semua indeks lebih dulu, jadi indeks di luar jangkauan menghasilkan galat tanpa mengubah apa pun.
- Kunci tidak dikenal di berkas vendor diabaikan (vendor boleh menambah kolom); metadata (nama, nomor seri, tanggal, id) tidak disimpan dan tidak diekspos.
- Masukan lebih dari 1 MiB ditolak sebelum diberikan ke `yaml-rust2`. Alias YAML ditolak (alias dapat mengembang menjadi pohon yang sangat besar), begitu pula dokumen ganda dan kunci ganda.
- `CalibError { path, reason }`, `Display` + `Error`. `path` adalah jalur kunci (mis. `calibration.mounting-parameters-per-beam.5.boresights`, nama kunci dipotong 64 karakter); `reason` statis. Tidak pernah memuat nilai masukan.

Modul `rustation_parse::summary` (ringkasan satu kali baca untuk `rustation info`; tidak menyimpan posisi EKF, tabel sudut, atau teks header, jadi `Debug`-nya aman dicetak).

- `SbgSummary::scan<R: Read>(R) -> Result<SbgSummary, SbgError>`: membaca sampai EOF; hanya galat I/O yang gagal. Isi: `stats` (`sbg::ReadStats`), `frames_by_id` (`BTreeMap<(class, msg), u64>`), `decode_errors` (frame dengan panjang payload salah dihitung, tidak fatal), `clock: Result<FitReport, TimeError>` (waktu perangkat di-unwrap untuk setiap pesan bertime; titik ikat dari `UtcTime::is_time_reference`), `imu_span: Option<(GpsTime, GpsTime)>` (IMU_SHORT pertama dan terakhir menurut urutan berkas lewat `ClockModel::gps`; `None` tanpa fit jam atau tanpa IMU), dan `events` (jumlah entri `EventC::event_offsets_us`, yaitu satu per event termasuk yang di waktu pesan).
- `sbg_undulation_m<R: Read>(R) -> Result<Option<f64>, SbgError>`: median EKF_NAV `undulation_m` (model geoid SBG di rover) atas seluruh aliran; `None` bila tidak ada EKF_NAV (pemanggil menjadikannya galat). Tanpa jam. Dipakai `rustation ppk --geoid-n sbg`.
- `summary::sbg_event_times<R: Read>(R) -> Result<SbgEvents { times: Vec<GpsTime>, overflows }, SbgEventError>`: waktu GPST tiap event EVENT_C (termasuk offset) dalam urutan berkas; `overflows` = jumlah pesan dengan bit overflow (ada event yang hilang). Galat: `Io`, `Clock`. Dipakai `rustation-camera`.
- `HesaiSummary::scan<R: Read>(R) -> Result<HesaiSummary, HesaiError>`: `stats` (`hesai::ReadStats`), `packets_by_mode` (`BTreeMap<u8, u64>`, kunci `ReturnMode::code`), `rpm: Option<(min, max)>`, `utc_first`/`utc_last` dari paket valid pertama dan terakhir. Tabel sudut dibaca pembaca tetapi tidak diekspos.

## Invariant
- Nilai teks header `.ys` (berisi nomor seri) dan lever arm tidak pernah dicetak atau di-log; `Debug` `GnssLeverArm` tersamar dan tes hanya mencetak jumlah.
- Pembacaan streaming; berkas 7 GB tidak dimuat utuh ke memori.
- Setiap galat menyebut berkas dan offset byte; tanpa `unwrap`, `expect`, atau panic di jalur data.
- Setiap byte masuk ke frame valid atau dihitung sebagai byte terlewat (format `.sbg` terbukti 100% frame pada data uji, lihat `docs/research/spike-sbg.md`).
- Layout pesan divalidasi dari panjang terukur, bukan hanya dokumentasi (EKF_EULER = 32 B pada firmware Qube 640).
- Lintang dan bujur dalam radian di seluruh tipe; derajat hanya di batas I/O.
- Property test dan fuzzing untuk setiap parser.
- Header `.hesai`: pembuka byte 0..133 (teks model/nomor seri) tidak dibaca dan tidak diekspos. Tabel sudut dibaca dan tersedia lewat getter `AngleTable` (dibutuhkan `geo`), tetapi nilainya tidak pernah dicetak atau di-log: `Debug` tersamar, tes hanya mencetak jumlah. `LidarReturn` juga tidak dicetak massal, karena elevasinya berasal dari tabel.
- `Packet::parse` menolak tanggal mustahil dan azimut >= 360°. Tanggal valid tetapi salah (UTC virtual sebelum lock GNSS, mis. 2000-01-01) tetap lolos; pemanggil membuang return di luar rentang waktu `.sbg`.
- `min_range_m` harus finit.
- Nilai kalibrasi `.profile` dan `.camera` (dan nama berkasnya, yang memuat nomor seri) bersifat sensitif per unit: tidak pernah dicetak, di-log, atau masuk ke repo. `Debug` semua tipe kalibrasi dan `Overrides` tersamar, `CalibError` hanya memuat jalur kunci, dan tes data hanya mencetak jumlah dan boolean.

## Non-goals
- Menulis format sensor.
- Konversi waktu ke GPST (dikerjakan `rustation-time`).

## Rujukan
AGENTS.md §4, §6; ADR-000; `docs/research/sbgecom.md`
