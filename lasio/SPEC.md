# SPEC: rustation-lasio

## Tujuan
Menulis point cloud ke LAS 1.4 PDRF 6 (tanpa warna) dan PDRF 7 (RGB 16 bit) atau LAZ, secara streaming. Titik langsung diteruskan ke penulis `las`; tidak ada buffer seluruh cloud.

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
}
```
- Ekstensi `.laz` (huruf besar/kecil tidak dibedakan) menulis LAZ, `.las` menulis LAS, selain itu galat `Options`.
- `Summary::min`/`max` adalah nilai ekstrem titik yang ditulis (nol bila tidak ada titik). Header menyimpan batas yang sama, dilebarkan ke grid 1 mm oleh `las`.
- `finish` wajib dipanggil. `Writer` yang dibuang tanpa `finish` menutup berkasnya (supaya `las` tidak panic), tetapi hasilnya tidak dianggap lengkap.
- Tipe `las` tidak muncul di API publik.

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
- Membaca LAS untuk pemrosesan.
- Format titik selain 6 dan 7.
- Klasifikasi, extra bytes, NIR, waveform, COPC.
- Memilih offset atau CRS (tugas pemanggil).

## Rujukan
ADR-003; `docs/research/las-laz.md`
