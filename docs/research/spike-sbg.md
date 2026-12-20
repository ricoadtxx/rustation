# Hasil spike: membaca `.sbg` dan mendekode IMU_SHORT

- Tanggal: 2026-12-20
- Branch: `spike/parse-sbg` (commit `e44c2ef`, tidak di-merge; branch dihapus setelah kodenya pindah ke `parse/src/sbg/`, PR #6)
- Kode: crate `spike/sbg/` hanya dengan std, tanpa dependensi. Ditulis dari [sbgecom.md](sbgecom.md) (dokumentasi publik), tanpa membaca kode pustaka sbgECom.
- Exit criterion Tahap 0 #4: **terpenuhi**.

## Yang dikerjakan spike

- Pembaca frame streaming (`BufReader`, buffer 64 KiB): cari sync `FF 5A`, periksa panjang (≤ 4086), CRC-16, dan ETX. Kalau gagal, resinkron satu byte. Setiap byte masuk ke frame valid atau dihitung sebagai byte terlewat.
- Dekode IMU_SHORT (msg 44, 32 byte) ke satuan SI dengan f64: accel ÷ 1 048 576 (m/s²), gyro ÷ 67 108 864 (rad/s; ÷ 12 304 174 bila bit skala tinggi aktif), suhu ÷ 256 (°C).
- Timestamp u32 µs dibuka ke u64 (menangani wrap 2³² µs).
- 12 unit test: nilai cek CRC-16/KERMIT (`"123456789"` → 0x2189), dekode IMU sintetis, byte sampah, CRC rusak, ETX rusak, frame terpotong, LENGTH > 4086, frame panjang maksimum, frame extended, wrap timestamp, dan 200 buffer acak tanpa panic.
- Gerbang: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (12 lulus), `cargo build --release`.

## Hasil pada data uji

Hanya ringkasan statistik; isi berkas tidak dibaca ke konteks.

| | sample1 (terbuka) | sample2 (hutan) |
|---|---|---|
| Ukuran berkas | 33 141 883 B | 38 497 185 B |
| Frame valid | 578 177 | 672 716 |
| Byte tercakup frame valid | 100,0000% | 100,0000% |
| Byte terlewat / CRC gagal / ETX gagal / frame extended | 0 / 0 / 0 / 0 | 0 / 0 / 0 / 0 |
| Kelas semua frame | 0x00 | 0x00 |
| Sampel IMU_SHORT | 342 139 | 399 093 |
| Rentang waktu IMU | 1710,690 s | 1995,464 s |
| Δt median / laju | 5,0000 ms / 200,000 Hz | 5,0000 ms / 200,000 Hz |
| Δt menyimpang > 10% | 0 | 0 |
| Wrap timestamp | 0 | 0 |
| Sampel skala gyro tinggi | 0 | 0 |
| Suhu IMU | 37,65 → 50,01 °C | 51,16 → 59,58 °C |
| Jendela 1 s paling tenang: \|rata-rata accel\| | 9,904 m/s² (std 0,31) | 9,749 m/s² (std 0,30) |
| Rata-rata accel di jendela itu | [−0,62, −0,09, −9,88] | [−0,67, −0,17, −9,72] |

Jumlah frame sample1 sama persis dengan yang tercatat di dokumentasi prototipe (578 177 frame, 0 CRC gagal).

Histogram pesan (kelas 0x00, sama di kedua penerbangan):

| msg | Nama (dokumentasi publik) | Panjang payload | Laju |
|---|---|---|---|
| 1 | (tidak di riset) | 26 | 1 Hz |
| 2 | UTC_TIME | 33 | 1 Hz |
| 6 | EKF_EULER | **32** (dokumentasi v6.1: 40) | 50 Hz |
| 8 | EKF_NAV | 72 | 50 Hz |
| 13, 14, 15 | (tidak di riset) | 44, 62, 32 | 5 Hz |
| 26 | EVENT_C | 14 | 0,5 Hz |
| 31 | GPS1_RAW | 8–256 | aliran byte, tanpa timestamp di awal |
| 44 | IMU_SHORT | 32 | 200 Hz |
| 45, 48, 50 | (tidak di riset) | 14; 23–160; 396–422 | 1 Hz; tak teratur; ~1 Hz |

## Kesimpulan

1. Berkas `.sbg` adalah frame sbgECom yang berurutan sejak offset 0, tanpa header atau trailer. Ini menjawab asumsi di sbgecom.md.
2. CRC-16 (reflected 0x8408, init 0, dari MSG sampai akhir DATA) dan ETX `0x33` terkonfirmasi pada ±1,25 juta frame nyata.
3. Kelas LOG_ECOM_0 = 0x00. Ini menyelesaikan konflik dokumentasi (0x00 vs 0x01).
4. IMU_SHORT 200 Hz terdekode tanpa galat dan tanpa celah waktu. Skala accel masuk akal: |rata-rata| di jendela tenang sekitar 1% dari g, dan sumbu z bernilai sekitar −9,8 m/s², konsisten dengan badan FRD (z ke bawah). Konvensi sumbu final tetap harus diverifikasi dari dokumentasi SBG.
5. Rata-rata |accel| di 10 detik pertama 10,5 m/s² karena platform belum diam (vektor rata-ratanya 10,2 m/s² dengan sumbu x −3,6). Jadi itu bukan bukti salah skala.

## Implikasi untuk `parse` (v0.1 langkah 1)

- Layout payload ditentukan dari panjang yang terukur, bukan dari dokumentasi saja. EKF_EULER berukuran 32 B, bukan 40 B. Versi firmware lebih lama daripada dokumentasi v6.1, jadi setiap pesan yang dipakai harus divalidasi panjangnya.
- Wrap timestamp belum muncul di data (kedua penerbangan < 71,6 menit). Penanganannya baru diuji dengan unit test.
- GPS1_RAW diperlakukan sebagai aliran byte yang disambung lintas frame.
- Spike menyimpan semua Δt dan sampel di memori. Parser sebenarnya harus streaming penuh.
