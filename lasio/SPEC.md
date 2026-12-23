# SPEC: rustation-lasio

## Tujuan
Menulis point cloud ke LAS 1.4 PDRF 6 (tanpa warna) dan PDRF 7 (RGB 16 bit) atau LAZ, secara streaming. Titik langsung diteruskan ke penulis `las`; tidak ada buffer seluruh cloud. Juga membaca `.las`/`.laz` dengan desimasi untuk ditampilkan, menulis ulang LAS/LAZ buatan RUSTATION dengan kompresi lain, dan menggabungkan beberapa hasil menjadi satu berkas.

## API publik
```rust
pub const SCALE_M: f64 = 0.001;
pub const QUANTIZATION_TOL_M: f64;       // SCALE_M / 2 + 1e-8: galat terbesar koordinat tersimpan

pub struct Point {
    pub x: f64, pub y: f64, pub z: f64,  // meter, CRS peta pilihan pemanggil
    pub gps_time: GpsTime,               // rustation_time
    pub intensity: u16,
    pub return_number: u8,               // 1..=15
    pub number_of_returns: u8,           // return_number..=15
    pub scan_angle_rad: f64,
    pub point_source_id: u16,
    pub rgb: Option<[u16; 3]>,           // Some bila Options::color, None bila tidak
}

pub struct Options {
    pub color: bool,                     // false: PDRF 6, true: PDRF 7
    pub offset_m: [f64; 3],              // offset koordinat, dipilih pemanggil
    pub wkt: String,                     // WKT OGC CRS, wajib, tanpa karakter NUL
    pub creation_date: (u16, u16),       // (tahun, hari ke-n mulai 1); bukan jam dinding
}

pub struct Writer { .. }
impl Writer {
    pub fn create(path: impl AsRef<Path>, options: Options) -> Result<Writer, LasioError>;
    pub fn write(&mut self, p: &Point) -> Result<(), LasioError>;
    pub fn finish(self) -> Result<Summary, LasioError>;
}
pub struct Summary { pub points: u64, pub min: [f64; 3], pub max: [f64; 3] }

pub enum LasioError {
    Point { index: u64, reason: &'static str },   // index titik yang diterima, mulai 0
    Options(&'static str),
    Io { path: PathBuf, source: io::Error },
    Backend { path: PathBuf, reason: &'static str },
    Cancelled,                                    // dari read_cloud dan convert
}

pub struct ViewSample { .. }                      // salinan tipis untuk tampilan
impl ViewSample {
    pub fn new(max_points: usize, offset_m: [f64; 3]) -> ViewSample;
    pub fn push(&mut self, p: &Point);             // titik yang sudah diterima Writer
    pub fn write(self, path: impl AsRef<Path>, options: Options) -> Result<u64, LasioError>;
}

pub fn convert(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,                     // ekstensi memilih LAS atau LAZ
    overwrite: bool,
    progress: &mut dyn FnMut(u64, u64) -> bool,   // (selesai, total); false membatalkan
) -> Result<u64, LasioError>;                     // jumlah titik

pub fn read_cloud(
    path: impl AsRef<Path>,
    max_points: usize,                            // minimal 1
    progress: &mut dyn FnMut(u64, u64) -> bool,   // (selesai, total); false membatalkan
) -> Result<Cloud, LasioError>;
pub struct Cloud {
    pub origin: [f64; 3],                         // titik tersimpan pertama, dibulatkan ke meter
    pub min: [f64; 3], pub max: [f64; 3],         // batas titik tersimpan
    pub total: u64,                               // jumlah titik menurut header
    pub has_color: bool,
    pub time_origin: Option<GpsTime>,             // waktu untuk time_s == 0
    pub points: Vec<CloudPoint>,
}
pub struct CloudPoint {
    pub pos: [f32; 3],                            // meter relatif origin
    pub time_s: f32,
    pub intensity: u16,
    pub return_number: u8,
    pub flight_line: u16,                         // point_source_id
    pub rgb: [u16; 3],                            // nol bila has_color false
}
```
- Ekstensi `.laz` (huruf besar/kecil tidak dibedakan) menulis LAZ, `.las` menulis LAS, selain itu galat `Options`.
- `Summary::min`/`max` adalah nilai ekstrem titik yang ditulis (nol bila tidak ada titik). Header menyimpan batas yang sama, dilebarkan ke grid 1 mm oleh `las`.
- Bila `create` gagal sesudah berkas dibuat atau dikosongkan, berkas itu dihapus (penghapusan yang gagal tidak mengganti galat asli).
- `finish` wajib dipanggil. `Writer` yang dibuang tanpa `finish` menutup berkasnya (supaya `las` tidak panic), tetapi hasilnya tidak dianggap lengkap.
- Tipe `las` tidak muncul di API publik.

## Pembacaan untuk tampilan
- Setiap titik ke-k disimpan, mulai dari titik pertama, dengan `k = ceil(total / max_points)`; `total` dari header. Berkas dibaca per batch (paling banyak 200000 titik atau 16 MiB), jadi memori sebanding dengan titik yang disimpan, bukan ukuran berkas. Semua titik tetap didekode.
- `progress` dipanggil sebelum batch pertama dan sesudah tiap batch; pembatalan berlaku di batas batch.
- `time_s` adalah selisih GPS time terhadap titik tersimpan pertama yang punya waktu, sebagai `f32` (cukup untuk tampilan: galat di bawah 1 ms pada 1 jam). `time_origin` hanya `Some` untuk Adjusted Standard GPS Time; berkas dengan GPS week time tetap memberi `time_s` relatif. Tanpa waktu, `time_s` = 0.
- `origin` adalah titik tersimpan pertama yang dibulatkan ke meter; `min`/`max` dihitung dari titik tersimpan. Batas di header tidak dipakai sama sekali, karena program lain bisa menulisnya salah dan `f32` relatif terhadap origin yang jauh kehilangan presisi.
- Berkas tanpa titik memberi `Cloud` kosong dengan `origin`, `min`, `max` nol.
- Sebelum `las` membaca apa pun, header mentah diperiksa, karena `las` 0.11 mempercayai ukuran yang tertulis: tanda `LASF` versi 1.x; `header_size` minimal sesuai versi (227, 235, atau 375); offset data titik di dalam berkas dan paling banyak 16 MiB; semua VLR muat sebelum offset itu; untuk LAS 1.4 dengan EVLR, EVLR pertama (satu-satunya yang dibaca `las`) berada di dalam berkas dengan panjang paling banyak 64 MiB; untuk berkas tidak terkompresi, EVLR itu mulai paling jauh 16 MiB sesudah akhir titik (`las` menyimpan sela itu di memori; pada LAZ tidak). Akibatnya EVLR pertama di atas 64 MiB (misalnya waveform internal) ditolak.
- Galat lain: koordinat tidak hingga, jumlah titik kurang dari header (berkas terpotong), dan berkas rusak lain. `las` dan `laz` bisa panic pada masukan rusak, jadi pembacaan dibungkus `catch_unwind` dan panic menjadi galat `Backend` (pesan panic tetap tercetak di stderr).

## Salinan untuk tampilan
`ViewSample` mengumpulkan paling banyak `max_points` titik yang tersebar merata dari awan yang sedang ditulis, dalam urutan berkas, tanpa mengetahui jumlah totalnya lebih dulu: setiap titik ke-k disimpan, k digandakan (dan separuh titik tersimpan dibuang) saat penyangga mencapai `2 * max_points`, dan di akhir dipilih rata sampai `max_points` (indeks `i * M / max`). Awan yang lebih kecil disalin seluruhnya. Satu titik tersimpan 40 byte (koordinat sudah dibulatkan ke skala berkas), jadi memori puncak sekitar 400 MB pada 5 juta. Titiknya sama dengan titik di awan penuh; hanya batas di header bisa berbeda paling banyak 1 mm karena dihitung dari koordinat yang sudah dibulatkan. `write` menulis dengan `Options` yang sama (offset harus sama dengan `new`) dan menghapus berkasnya bila gagal. Hasilnya deterministik.

## Konversi LAS dan LAZ
- Hanya LAS 1.4 PDRF 6 atau 7; lainnya galat `Backend`. Juga ditolak, karena isinya akan hilang atau menjadi salah: lebih dari satu EVLR (`las` hanya membaca yang pertama), hitungan titik legacy yang bukan nol dan berbeda dari hitungan 64-bit, dan COPC (VLR `copc` menunjuk letak byte lama). Header mentah diperiksa seperti pada `read_cloud`, dan panic `las`/`laz` pada masukan rusak menjadi galat.
- Titik disalin per batch (paling banyak 200000 titik atau 16 MiB) sebagai byte rekaman mentah (`read`/`write_points`), jadi semua field (RGB, waktu GPS, kanal pemindai, flag, extra bytes) sama dan memori konstan.
- Skala, offset, VLR dan EVLR dibawa lewat `las::Builder`; VLR laszip lama dibuang dan yang baru ditambahkan bila keluaran LAZ. Sesudah writer ditutup, byte header berikut disalin dari masukan: 4..94 (file source id, global encoding, GUID, versi, system identifier, generating software, tanggal), 107..131 (hitungan legacy), 179..227 (batas), 247..375 (hitungan LAS 1.4). Tanpa ini `las` menghitung ulang batas dari titik yang sudah dibulatkan dan mengisi hitungan legacy.
- Yang tidak dipertahankan `las`: byte `reserved` VLR, teks non-ASCII pada user id atau deskripsi VLR, dan paket waveform. Berkas RUSTATION tidak memakai satu pun.
- Keluaran ditulis ke `<nama>.tmp-<pid>` di folder keluaran lalu di-rename, sehingga nama akhir tidak pernah berisi berkas setengah jadi dan berkas lama tidak rusak. Berkas sementara dihapus pada galat atau pembatalan; proses yang dimatikan paksa meninggalkannya.
- Masukan dan keluaran yang sama menurut `std::fs::canonicalize` adalah galat `Options` (hard link tidak terdeteksi, tetapi rename tidak mengubah isi masukan). Keluaran yang sudah ada adalah galat tanpa `overwrite`.
- LAZ tidak punya checksum: byte terkompresi yang rusak bisa terdekode menjadi nilai salah tanpa galat.
- Diuji: LAS ke LAZ ke LAS identik byte per byte, dan LAZ hasil `convert` identik dengan LAZ yang ditulis langsung oleh `Writer` (`lasio/tests/convert.rs`).

## Penggabungan
```rust
pub fn merge(
    inputs: &[impl AsRef<Path>], output: impl AsRef<Path>, overwrite: bool,
    progress: &mut dyn FnMut(u64, u64) -> bool,  // (selesai, total semua masukan)
) -> Result<Merged, LasioError>;
pub struct Merged { pub points: u64, pub id_shifts: Vec<u16> }  // id_shifts per masukan
```
- **Penggabungan tidak mengoreksi beda antar penerbangan** (tinggi, posisi); titik hanya disatukan.
- Paling sedikit 2 masukan LAS 1.4 PDRF 6/7, dengan syarat penolakan yang sama seperti `convert`. Masukan yang sama dua kali (menurut `canonicalize`) dan keluaran yang sama dengan salah satu masukan ditolak.
- Ditolak bila berbeda dari masukan pertama: format titik (6 lawan 7), CRS (isi semua record `LASF_Projection` dan bit WKT), skala, extra bytes (panjang dan VLR `LASF_Spec` 4), atau jenis GPS time. Semua masukan diperiksa sebelum ada yang ditulis; galat `Backend` menyebut berkasnya.
- Header, VLR, dan offset diambil dari masukan pertama; hitungan titik, hitungan per return, dan batas dihitung `las` dari titik gabungan; hitungan legacy nol. VLR lain milik masukan berikutnya tidak disalin.
- Offset masukan lain dikodekan ulang dengan menambah `round((offset_masukan - offset_keluaran) / skala)` pada `i32` tersimpan: persis bila selisih offset kelipatan 1 mm, selain itu galat paling banyak setengah langkah. Hasil di luar `i32` adalah galat.
- `point_source_id` bukan nol pada masukan berikutnya digeser sebesar id tertinggi yang sudah dipakai, supaya nomor jalur tetap berbeda; 0 (di luar jalur) tetap 0. Id di atas 65535 adalah galat.
- Field lain tidak diubah. Urutan titik: urutan masukan, lalu urutan dalam berkas. Deterministik.
- Titik disalin per batch sebagai byte rekaman, hanya x, y, z, dan `point_source_id` yang diubah di tempat. Berkas sementara, `overwrite`, pembatalan, dan penjaga panic sama seperti `convert`. Diuji di `lasio/tests/merge.rs`.

## Konvensi
- **Waktu:** Adjusted Standard GPS Time, yaitu GPST detik dikurangi 1e9, disimpan sebagai `f64` di kolom GPS time; global encoding bit 0 = 1. `t = (gps_time.as_ns() - 1_000_000_000_000_000_000) as f64 / 1e9`; pengurangan dalam integer nanodetik, jadi `f64` menyimpan sekitar 0,1 µs pada nilai saat ini. Di luar jangkauan `i64` galat.
- **Skala dan offset:** skala 0,001 m pada ketiga sumbu; offset dari `Options`. Koordinat dibulatkan ke 1 mm terdekat (galat ≤ `QUANTIZATION_TOL_M`).
- **Sudut pindai:** radian → derajat → `i16` dalam satuan 0,006° (dibulatkan ke terdekat), dibatasi ±30000 (jangkauan sah LAS 1.4). `las` memotong `deg / 0,006_f32` ke `i16`, jadi lasio memberi `f32` yang dipastikan jatuh tepat pada satuan itu (diuji untuk seluruh `i16`).
- **Header:** LAS 1.4, PDRF 6 atau 7, global encoding = bit 0 (adjusted standard GPS time) + bit 4 (WKT), tanpa bit lain. VLR `LASF_Projection` record 2112 berisi WKT diakhiri NUL. System identifier `RUSTATION`, generating software `rustation <versi paket>`, tanggal dari `Options`, GUID nol. Tidak ada jam dinding di berkas (`Header::default()` di `las` memakai `Utc::now()`; lasio membangun header dari `Builder` dan mengisi tanggal dari `Options`), jadi keluaran deterministik.
- **Hitungan titik:** `las` mengisi hitungan legacy 32 bit (offset 107 dan 111); LAS 1.4 mewajibkan nol untuk PDRF 6 ke atas, jadi `finish` menimpa 24 byte itu dengan nol. Hitungan sebenarnya ada di u64 offset 247 dan 15 hitungan per return di offset 255.
- **Validasi tiap titik** (galat `Point` dengan indeks, tanpa panic): koordinat tidak hingga atau di luar `i32` relatif offset; return di luar 1..=15; `number_of_returns` di bawah `return_number` atau di atas 15; `rgb` tidak cocok dengan `color`; sudut tidak hingga atau di luar ±30000 satuan; waktu di luar jangkauan.
- Galat tidak memuat nilai titik. Galat `las` dipetakan ke alasan statis, kecuali galat I/O yang membawa jalur berkas.
- Setelah galat dari `las` saat menulis titik, writer tertandai rusak: `write` dan `finish` berikutnya galat, karena hitungan header `las` bisa sudah memuat titik yang hilang. Bila `finish` galat, berkas tidak valid dan pemanggil harus membuangnya.

## Invariant
- Memakai crate `las` dengan fitur `laz-parallel` (ADR-003); crate lain tidak melihat tipe `las`.
- Keluaran sama byte-per-byte untuk masukan dan `Options` yang sama, pada LAS maupun LAZ, berapa pun jumlah thread. Dicakup tes di `lasio/tests/lasio.rs`.
- Jalur data tanpa `unwrap`, `expect`, atau panic.
- Berkas terbaca di CloudStation dan alat pihak ketiga tim (Global Mapper): dicek manual oleh pemilik dengan `cargo run -p rustation-lasio --example sample -- <folder>`.

## Determinisme LAZ
`las::Writer::write_point` memasukkan satu titik per panggilan ke `laz::ParLasZipCompressor`, yang menumpuknya sampai satu chunk penuh (50000 titik) lalu memampatkannya di thread pemanggil. Jalur ini tidak memakai rayon sama sekali, sehingga keluaran tidak bisa bergantung pada jumlah thread. Rayon baru dipakai bila penulis `las` diberi blok titik besar lewat `write_points` (beberapa chunk dimampatkan paralel). Tes memeriksa kedua jalur: 1 thread lawan 4 thread memberi berkas identik. Bila lasio nanti memakai `write_points` untuk kecepatan, tes yang sama menjaga determinismenya.

## Non-goals
- Membaca LAS untuk pemrosesan (`read_cloud` hanya untuk tampilan).
- Mengonversi berkas selain LAS 1.4 PDRF 6 dan 7.
- Format titik selain 6 dan 7.
- Klasifikasi, extra bytes, NIR, waveform, COPC.
- Memilih offset atau CRS (tugas pemanggil).

## Rujukan
ADR-003; `docs/research/las-laz.md`
