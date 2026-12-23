# SPEC: rustation-gnss

## Tujuan
Menyambung aliran GPS1_RAW menjadi UBX, mengubahnya ke RINEX dengan `convbin`, membangkitkan konfigurasi `rnx2rtkp` dari struct bertipe, menjalankan PPK sebagai proses eksternal, membaca berkas `.pos`, serta menyediakan data mutu per satelit (status solusi RTKLIB, pengamatan RINEX 3, DOP). Langkah 3a: hanya library; CLI ada di langkah 3b.

## API publik
- `Rtklib::locate()`: folder dari env `RUSTATION_RTKLIB`, bila tidak ada `rtklib/` di samping executable. `Rtklib::at(dir)`: folder tertentu. Keduanya memeriksa `convbin` dan `rnx2rtkp` (`EXE_SUFFIX`); gagal = `GnssError::NotFound`. Env yang diset tetapi salah tidak jatuh ke cadangan.
- `Rtklib::run(Tool, args, timeout) -> Output`: proses dengan stdout/stderr ditangkap (dikuras di thread), `try_wait` berkala, lalu `kill` saat lewat batas (`GnssError::Timeout`). Exit code dikembalikan apa adanya; pemanggil menilai dari berkas keluaran.
- `extract_ubx(sbg: Read, out: Write) -> UbxStats { frames, bytes }`: menyambung payload GPS1_RAW sesuai urutan berkas. Frame lain dan frame rusak (CRC) dilewati oleh `FrameReader`.
- `convbin(&Rtklib, ubx, out_dir, timeout) -> Rinex { obs, nav }`: menulis `rover.obs` dan `rover.nav` (RINEX 3.04). Berhasil hanya bila keduanya ada, tidak kosong, dan obs punya `END OF HEADER` serta minimal satu epoch; jika tidak `GnssError::NoOutput`, juga saat exit code 0.
- `PpkConfig` (+ `Default`), `BasePosition::{Llh { lat_rad, lon_rad, h_ellipsoid_m }, RinexHeader}`, `PpkConfig::to_conf() -> Result<String>` (nilai di luar jangkauan = `BadConfig`).
- `rnx2rtkp(&Rtklib, &PpkConfig, rover_obs, base_obs, navs, out_pos, timeout) -> PosSummary`: menulis `<out_pos>.conf`, menjalankan `rnx2rtkp -k conf -o out_pos rover base navs...`. Berhasil hanya bila `.pos` terbaca, punya epoch, dan rentang waktunya di dalam rentang obs rover (toleransi `tolerance::POS_SPAN_NS`).
- `rnx2rtkp_with_progress(..., on_poll)`: seperti `rnx2rtkp`, dan memanggil `on_poll` di thread pemanggil berkali-kali selama solver berjalan, dengan epoch GPST terakhir yang dicetak RTKLIB ke stderr (`processing : ...`), atau `None` sebelum yang pertama. Pada solusi `combined` epoch maju di sepanjang rentang rover lalu mundur. Teks rusak diabaikan; teks yang terpotong di antara dua pembacaan tetap terbaca.
- `read_pos(BufRead) -> Vec<PosEpoch>`, `summarize(&[PosEpoch]) -> PosSummary { epochs, by_quality, fix_pct, t0, t1 }`, `Quality::{Fix, Float, Sbas, Dgps, Single, Ppp}` (Q=1..6).
- `summarize_window(&[PosEpoch], t0, t1) -> PosSummary`: seperti `summarize`, hanya epoch dengan `t0 <= t <= t1` (inklusif); dipakai untuk fix % per jalur terbang.
- `obs_span(path) -> ObsSpan { first, last, epochs }`, `has_snr(path) -> bool`, `l1_snr_below(path, mask_dbhz) -> SnrCount { below, total }` (pengamatan satelit GPS, GLONASS, Galileo dengan SNR L1 di bawah mask; SNR kosong tidak dihitung; hanya RINEX 3): pembaca RINEX minimal.
- `antenna_delta(path) -> Option<[E, N, H]>`: baris header `ANTENNA: DELTA H/E/N` (tiga F14.4; berkas memuat urutan H, E, N), urutan ENU sama dengan `PpkConfig::base_antenna_enu_m`. `None` bila baris tidak ada; baris rusak atau tidak hingga = `GnssError::Rinex` tanpa mengulang teksnya. RINEX 2 dan 3 sama.
- `find_base_obs(dir) -> Vec<PathBuf>`: berkas `.yyo` atau `.obs` langsung di folder; pipeline memakainya hanya bila tepat satu (CLI dan GUI).
- `obs_header(path) -> ObsHeader { antenna_enu_m, marker, approx_ecef_m }`: `ANTENNA: DELTA H/E/N`, `MARKER NAME`, dan `APPROX POSITION XYZ` (nol atau tidak terbaca = tidak ada). Tanpa `Debug`: memuat posisi.
- `stat_path(pos) -> PathBuf`: berkas status yang ditulis `rnx2rtkp` di samping `.pos` (nama `.pos` ditambah `.stat`).
- `read_status(BufRead) -> Vec<SatStatus { t, sat, freq, az_rad, el_rad, used, fixed }>`: baris `$SAT` berkas status, satu entri per (waktu, satelit, frekuensi), terurut menurut ketiganya. Lihat bagian "Berkas status".
- `PosSummary::status_fresh`: diisi hanya oleh `rnx2rtkp` (dari `summarize` selalu salah).
- `read_obs(path, t0, t1) -> Observations`: pengamatan RINEX 3 per epoch dalam jendela `t0 <= t <= t1`. `Observations::epochs()` menghasilkan `(GpsTime, &[SignalObs])`; `SignalObs` memuat `sat`, `code()` (band dan atribut, mis. `1C`), `c_m()`, `l_cycles()`, `d_hz()`, `s_dbhz()`, masing-masing `Option<f64>`. Kolom kosong atau nol berarti tidak ada (RINEX menulis pengamatan hilang dengan salah satu cara itu). Baris kelanjutan `SYS / # / OBS TYPES` dibaca; record kejadian dan cycle slip (flag > 1) serta sistem tanpa daftar tipe dilewati. RINEX 2 dan berkas berwaktu GLO atau BDT ditolak (`GnssError::Rinex`). Waktu dibaca sebagai GPST tanpa koreksi jam penerima. Satu record 32 byte.
- `dop(&[(az_rad, el_rad)]) -> Option<Dop { gdop, pdop, hdop, vdop, tdop }>`: satu entri per satelit (bukan per frekuensi), sumbu lokal timur-utara-atas, satu jam penerima (tanpa offset antarsistem, sehingga nilai multi-konstelasi sedikit optimistis). `None` bila satelit kurang dari 4, sudut tidak hingga, atau geometri singular (`tolerance::DOP_MIN_EIGEN_RATIO`).
- `SatId { system, prn }`: tampil sebagai `G05`.
- `GnssError`: `NotFound`, `Spawn`, `Wait`, `Timeout`, `NoOutput`, `Io`, `Stream`, `Sbg`, `Rinex`, `Pos`, `Status`, `BadConfig`.

## Format `.pos` yang dibaca
Konfigurasi menetapkan `out-solformat=llh`, `out-timesys=gpst`, `out-timeform=tow`, `out-timendec=3`, `out-degform=deg`, `out-height=ellipsoidal`. Baris data: `week tow lat(deg) lon(deg) h(m) Q ns sdn sde sdu sdne sdeu sdun age ratio` (15 kolom, dipisah spasi). Baris berawalan `%` dan baris kosong dilewati. Parser membutuhkan minimal 10 kolom pertama; `sdne`, `sdeu`, `sdun` dibaca ke `PosEpoch::sd_cross_m` bila ada (0 bila kurang dari 13 kolom). Galat hanya menyebut nomor baris. RTKLIB-EX membulatkan waktu epoch ke 0,1 s.

## Berkas status (`.stat`)
Konfigurasi menetapkan `out-outstat=residual`; baris solusi `.pos` sama persis dengan `off` (diuji pada kedua penerbangan sampel). Berkas berukuran belasan MB per penerbangan. Berkas lama dihapus sebelum `rnx2rtkp` dijalankan; tidak adanya berkas status bukan galat PPK. Bila berkas lama tidak bisa dihapus (misalnya terkunci), PPK tetap berjalan dan `PosSummary::status_fresh` bernilai salah: berkas di `stat_path` tidak boleh dibaca, juga bila `rnx2rtkp` ternyata bisa menimpanya.

Susunan baris diambil dari `rtkoutstat` di [`src/rtkpos.c` rtklibexplorer/RTKLIB v2.5.1](https://github.com/rtklibexplorer/RTKLIB/blob/v2.5.1/src/rtkpos.c): `$SAT,week,tow,sat,frq,az,el,resp,resc,vsat,snr,fix,slip,lock,outc,slipc,rejc,...`; `az` dan `el` dalam derajat, `frq` mulai dari 1, `fix` 0 = tanpa data, 1 = float, 2 = fixed, 3 = hold. Dari baris `$POS,week,tow,stat,posx,posy,posz,...` hanya `week`, `tow`, dan `stat` (1 = fix) yang dibaca; kolom posisi tidak pernah diurai atau disimpan. Baris lain dilewati; baris `$SAT` atau `$POS` rusak menghasilkan `GnssError::Status` yang hanya menyebut nomor baris. RTKLIB menulis baris hanya untuk epoch yang punya solusi, dan baris `$SAT` hanya untuk satelit yang lolos pemeriksaan L1 pada solusi single point (`ssat->vs`). Satelit dengan L1 lemah (SNR mask) yang dipakai lewat L2 saja tidak tercatat: hitungan used dan fixed bisa terlalu rendah, DOP terlalu tinggi, dan elevasi serta azimut punya celah. Data itu tidak tersedia di berkas status. `tow` 604800.000 (akhir pekan yang dibulatkan) dibaca sebagai awal minggu berikutnya.

Pada solusi `combined` berkas memuat lintasan maju lalu mundur. Keduanya digabung per (waktu, satelit, frekuensi): `az` dan `el` dari baris pertama, `used` benar bila `vsat=1` di salah satu lintasan, `fixed` benar bila di salah satu lintasan baris yang sama memuat `vsat=1` dan `fix` 2 atau 3, dan baris `$POS` sebelumnya berwaktu sama dengan `stat` 1. Syarat `$POS` diperlukan karena pada epoch float `fix` 2 hanya berarti satelit dicoba dalam resolusi ambiguitas. Tanpa `$POS` yang cocok, satelit tidak fixed. Satu lintasan bisa fix sementara hasil gabungan tidak: untuk mutu epoch pakai `Q` di `.pos`.

## Pengaturan PPK bawaan
Pengaturan ini ialah konfigurasi yang diuji pada kedua penerbangan sampel, **belum** "pengaturan tervalidasi" (AGENTS.md §14): kinematic, L1+L2, combined, elmask 15 derajat, navsys GPS+GLO+GAL (13), `armode=continuous`, `gloarmode=off`, `rejionno=5`, `timeinterp=on`, SNR mask L1 35 dB-Hz di rover dan base (L2 tanpa mask), offset antena base 0, `out-outstat=residual` (hanya keluaran tambahan, disetujui pemilik). Nama kunci dari contoh `f9p_ppk.conf` RTKLIB-EX 2.5.1; seluruh kunci selain `file-*` ditulis eksplisit. Mengubah nilai ini perlu persetujuan pemilik. `rejionno` ialah ambang residual fase double-difference dalam meter (kode memakai `rejcode`), diubah dari 2 (contoh `f9p_ppk.conf`) ke 5 pada 2026-12-23: fix sample1 99,53% menjadi 100%, sample6 97,24% menjadi 100%; di sample6 innovation INS yang ditolak turun dari 15 ke 8 dan separasi horizontal RMS dari 5,3 cm ke 3,5 cm. Risiko: cycle slip 2 sampai 5 m yang lolos dari uji geometry-free dan tanda LLI tidak lagi tertahan ambang ini; periksa pada penerbangan hutan berikutnya.

## Invariant
- RTKLIB-EX 2.5.1 dipanggil sebagai proses eksternal dengan timeout; keberhasilan dinilai dari keluaran (berkas ada, tidak kosong, epoch cocok), bukan exit code (ADR-002).
- SNR mask dimatikan otomatis bila obs rover atau base tidak memuat observasi SNR.
- Path yang diberikan ke tool memakai pemisah asli OS (RTKLIB di Windows salah membaca path campuran `\` dan `/`).
- Berkas lama (`rover.obs`, `.nav`, `.pos`) dihapus sebelum tool dijalankan, supaya keluaran basi tidak lolos.
- Waktu seluruhnya `GpsTime` (GPST); RINEX dari `convbin` dibaca sebagai GPST. Radian di dalam; derajat hanya di teks `.conf` dan `.pos`.
- Perpustakaan tidak pernah membaca `koordinat_base.txt`; posisi base diberikan pemanggil (tinggi ellipsoid, bukan orthometric).

## Sensitivitas
Posisi base dan rover, baris `APPROX POSITION XYZ`, dan kolom posisi `.pos` tidak boleh masuk log, galat, atau pesan assert. `Debug` untuk `BasePosition` dan `PosEpoch` menyembunyikan posisi. Galat parser `.pos` hanya memuat nomor baris. `<out_pos>.conf` memuat posisi base saat `BasePosition::Llh` dipakai dan `<out_pos>.stat` memuat posisi rover: perlakukan keduanya seperti data penerbangan.

## Uji
Unit (semua OS): `extract_ubx`, `to_conf`, `read_pos`, `read_status`, `read_obs`, `dop`, RINEX, timeout; property test byte sembarang untuk `read_status` dan `read_obs`. `tests/rtklib_bin.rs`: biner asli pada input salah (dilewati tanpa RTKLIB, kecuali `RUSTATION_REQUIRE_RTKLIB=1`). `tests/ppk_data.rs`: UBX, RINEX, PPK, berkas status, dan pengamatan rover pada sample1 dan sample6 (butuh `RUSTATION_DATA` dan RTKLIB; hanya jumlah dan fix % dicetak).

## Non-goals
- Menulis ulang algoritma PPK.
- FFI ke RTKLIB pada v0.1.
- Membaca RINEX 2 untuk rentang epoch dan pengamatan; membaca residual dari berkas status.

## Rujukan
ADR-002; `docs/research/rtklib.md`; `docs/research/rtklib-verifikasi.md`
