# SPEC: rustation-time

## Tujuan
Satu tipe waktu GPST untuk seluruh kode, dan satu-satunya jalur konversi dari waktu perangkat (jam sensor) ke GPST. Juga rumah toleransi numerik terpusat (AGENTS.md §6).

## API publik
- `GpsTime(i64)`: nanodetik sejak 1980-01-06 00:00:00 GPST. Tidak melilit, jadi punya `Ord`. `from_ns`, `as_ns`, `from_week_tow_ms(week, tow_ms)` (jenuh pada minggu yang tidak masuk akal), `week_sow() -> (i64, f64)` (minggu dengan pembagian floor, SOW di `[0, 604800)`; `f64` hanya untuk batas I/O seperti SBET dan `.pos`).
- `DeviceTimeUs(pub u32)`: waktu perangkat, mikrodetik sejak daya menyala, melilit pada 2^32 (sekitar 71,6 menit). Tanpa `Ord`; selisih dengan `wrapping_sub`. `rustation_parse::sbg` me-reexport-nya.
- `DeviceClock`: `new()`, `unwrap(DeviceTimeUs) -> u64`. Nilai pertama diambil apa adanya; berikutnya dipilih `u64` dengan 32 bit bawah sama yang terdekat dengan hasil terakhir (selisih bertanda `i32`). Langkah mundur kecil (pesan sedikit tidak berurutan) tidak menambah lilitan. Mundur yang akan melewati 0 mengembalikan nilai 32 bit apa adanya tanpa menggeser acuan. Beri makan semua pesan sesuai urutan berkas. Prasyarat: dua nilai berurutan berjarak kurang dari 2^31 µs (~35,8 menit); celah lebih besar salah dibuka tanpa peringatan.
- `UtcDateTime { year, month, day, hour, minute, second (0..=60), nanosecond }`. Divalidasi saat dipakai (bulan, hari termasuk tahun kabisat, jam, menit, detik, nanodetik, tahun >= 1980). `second = 60` dihitung sebagai detik berikutnya (saat leap second).
- `GpsTime::from_utc(&UtcDateTime, leap_seconds: i64) -> Result<GpsTime, &'static str>`: GPST = UTC + leap (GPST - UTC, mis. dari `FitReport::leap_seconds`). Err bila tanggal/jam tidak valid. Dipakai `rustation_parse::hesai`, yang menyimpan tanggal UTC di paket.
- `TiePoint { device_us: u64, utc: UtcDateTime, gps_tow_ms: u32 }`: hanya titik yang sudah lolos cek status.
- `ClockModel::fit(&[TiePoint]) -> Result<ClockModel, TimeError>`, `gps(device_us: u64) -> GpsTime` (jenuh di luar rentang `i64`), `report() -> &FitReport { tie_points, used, outliers, max_abs_residual_ns, leap_seconds }`.
  - Tiap titik: minggu GPS dipilih supaya GPST paling dekat dengan UTC dari tanggal. Leap second penerbangan = median dari GPST - UTC yang dibulatkan ke detik; nilainya harus antara 0 dan 60 s. Bila lebih dari 1% titik punya leap bulat yang berbeda, hasilnya `InconsistentLeap`.
  - Offset = median(GPST - waktu perangkat x 1000) (elemen tengah bawah untuk jumlah genap).
  - Sebuah titik dibuang dan dihitung sebagai outlier bila leap-nya menyimpang lebih dari `LEAP_INTEGER_TOLERANCE_NS` dari leap penerbangan, atau |residu| jamnya > `CLOCK_TIE_RESIDUAL_NS`. Jadi satu UTC_TIME yang rusak tidak menggagalkan penerbangan. Lebih dari 1% titik terbuang menghasilkan `TooManyOutliers`.
- `TimeError`: `NoTiePoints`, `TooManyOutliers { used, outliers }`, `InconsistentLeap { device_us, leap_ns }`, `InvalidUtc { device_us, reason }`. Titik yang UTC/TOW-nya tidak valid (termasuk tahun di luar 1980–2200) dihitung sebagai outlier; `InvalidUtc` hanya dikembalikan bila tidak ada satu pun titik yang valid.
- `tolerance`: `CLOCK_TIE_RESIDUAL_NS` (100 000), `CLOCK_MAX_OUTLIER_PERCENT` (1), `LEAP_INTEGER_TOLERANCE_NS` (1 000 000). Perubahan butuh persetujuan pemilik (AGENTS.md §14).

## Invariant
- Satu tipe waktu: GPST, `i64` nanodetik. Aritmetika waktu memakai bilangan bulat; `f64` hanya di `week_sow`.
- Waktu perangkat menjadi GPST hanya lewat `ClockModel`. Tidak ada tabel leap second: leap diturunkan dari tanggal UTC dan TOW, sehingga tidak bisa kedaluwarsa.
- Laju jam dianggap 1: jam perangkat tersinkron PPS (terukur: drift 0,000 ppm pada kedua penerbangan sampel). Drift nyata muncul sebagai residu besar dan gagal keras (`TooManyOutliers`), tidak diam-diam.
- Leap second di tengah penerbangan ditolak (`InconsistentLeap`); ditangani bila data nyata memilikinya.
- Tanpa `unwrap`, `expect`, atau panic di jalur data; galat menyebut waktu perangkat titik yang bermasalah.

## Non-goals
- Skala waktu lain (TAI, GLONASS) dan tabel leap second.
- Estimasi drift atau skala jam (model laju bebas).
- Format I/O (SBET, `.pos`) selain pembantu `week_sow`.

## Rujukan
AGENTS.md §6, §14; `docs/research/sbgecom.md` §8-9
