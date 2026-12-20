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

Catatan: EKF_EULER berukuran 32 B pada firmware Qube 240 (terukur) dan 40 B menurut dokumentasi v6.1 (8 byte terakhir deklinasi/inklinasi magnetik); keduanya diterima, 8 byte tambahan diabaikan. Skala gyro IMU_SHORT berubah bila bit status 10 diset.

Galat: `SbgError::Io { offset, source }` untuk kegagalan baca; `DecodeError { msg, offset, expected, got }` untuk panjang payload yang tidak cocok dengan layout (tidak pernah panic).

## Invariant
- Pembacaan streaming; berkas 7 GB tidak dimuat utuh ke memori.
- Setiap galat menyebut berkas dan offset byte; tanpa `unwrap`, `expect`, atau panic di jalur data.
- Setiap byte masuk ke frame valid atau dihitung sebagai byte terlewat (format `.sbg` terbukti 100% frame pada data uji, lihat `docs/research/spike-sbg.md`).
- Layout pesan divalidasi dari panjang terukur, bukan hanya dokumentasi (EKF_EULER = 32 B pada firmware Qube 240).
- Lintang dan bujur dalam radian di seluruh tipe; derajat hanya di batas I/O.
- Property test dan fuzzing untuk setiap parser.

## Non-goals
- Menulis format sensor.
- Konversi waktu ke GPST (dikerjakan `rustation-time`).

## Rujukan
AGENTS.md §4, §6; ADR-000; `docs/research/sbgecom.md`
