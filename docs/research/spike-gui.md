# Spike penampil point cloud: egui/eframe + wgpu (ADR-005)

Tanggal: 2026-12-22. Cabang `spike/gui-pointcloud` (kode tidak di-merge). Hanya titik sintetis; `data/` tidak dibaca.

## Kesimpulan

**Lulus** untuk mesin dev. `egui_wgpu::CallbackTrait` cukup untuk penampil RUSTATION: depth buffer jalan, 20 juta titik tetap 90 FPS pada quad 2 px, dan UI tidak terganggu pekerjaan latar.

Syarat dan hal yang belum terbukti:

1. Kinerja pada GPU lemah (iGPU, laptop surveyor) **belum diukur**. Ukur di mesin beta sebelum v0.1.
2. Font bawaan egui **tidak lolos** `deny.toml`. Pakai fitur `system_fonts` sebagai gantinya (sudah dicoba, lolos).
3. NVDA/Narrator belum diuji. Yang terbukti hanya pohon UI Automation.

## Metode

- Mesin: AMD Threadripper PRO 5995WX (64 core), RAM 256 GB, NVIDIA RTX 4090 (driver 596.36), Windows 10 19045, layar 1920x1080 60 Hz. Tes berat lain berjalan di mesin yang sama, sehingga angka CPU dan waktu build bisa terpengaruh.
- Versi: rustc 1.100.1, eframe/egui/egui-wgpu 0.38.1, wgpu 30. eframe `default-features = false` dengan `accesskit`, `wgpu_no_default_features`, dan `default_fonts` (benchmark) atau `system_fonts` (varian akhir). wgpu: `dx12`, `vulkan`, `wgsl`.
- Titik: 16 byte (`[f32; 3]` relatif terhadap origin, `u32` intensitas + jalur). Warna dihitung di shader, jadi ganti mode warna tidak mengunggah ulang data. Buffer dipecah per 4 juta titik (64 MB), di bawah batas default 256 MB per buffer.
- Benchmark: `--bench 20` (pemanasan 3 detik tidak dihitung), `PresentMode::AutoNoVsync`, jendela tanpa dekorasi 1920x1080 piksel fisik, kamera berputar dan zoom. Area gambar titik sekitar 1635x1080 (sisanya panel samping).
- Waktu frame = selang antar panggilan `App::ui`.
- Memori: working set dari `K32GetProcessMemoryInfo`; memori GPU khusus dari counter Windows `GPU Process Memory`.
- Gambar diverifikasi lewat tangkapan layar aplikasi (titik, depth, overlay progres).

## Hasil GPU (RTX 4090, backend Vulkan default)

| Titik | Gambar | FPS | p95 (ms) | maks (ms) | Buffer titik (MB) | GPU khusus (MB) | Unggah (s) |
|---|---|---|---|---|---|---|---|
| 5 jt | titik 1 px | 867 | 1,49 | 9,3 | 80 | 326 | 1,0 |
| 5 jt | quad 2 px | 314 dan 319 | 3,69 dan 3,57 | 21,5 | 80 | 326 | 0,9 |
| 5 jt | quad 3 px | 323 | 3,46 | 5,2 | 80 | 326 | 0,9 |
| 20 jt | titik 1 px | 539 | 2,30 | 25,0 | 320 | 582 | 3,1 |
| 20 jt | quad 2 px | 91 | 11,49 | 12,5 | 320 | 582 | 3,1 |
| 20 jt | quad 3 px | 91 | 11,47 | 12,5 | 320 | 582 | 3,0 |
| 50 jt | titik 1 px | 275 | 4,17 | 5,5 | 800 | 1094 | 7,6 |
| 50 jt | quad 2 px | 38 | 27,08 | 28,2 | 800 | 1094 | 7,7 |
| 50 jt | quad 3 px | 38 | 27,18 | 50,8 | 800 | 1094 | 7,8 |

- Working set setelah unggah 123–157 MB, puncak 295–328 MB, tidak naik dengan jumlah titik (dibuat dan diunggah per potongan).
- Satu run 5 jt quad 2 px pertama mengalami satu frame macet 18,7 detik (FPS rata-rata 103). Dua run ulang normal (angka di tabel). Penyebab tidak diketahui; dugaan jendela tertutup atau tidak dirender oleh sistem (asumsi).
- Quad 2 px dan 3 px sama cepat pada 20 dan 50 jt: beban ada di vertex, bukan piksel. Perkiraan di RTX 4090: sekitar 1,8 miliar quad per detik dan 14 miliar titik 1 px per detik.

Backend DX12 (`WGPU_BACKEND=dx12`):

| Titik | Gambar | FPS | p95 (ms) | GPU khusus (MB) | Working set (MB) |
|---|---|---|---|---|---|
| 5 jt | titik | 715 | 1,81 | 207 | 179 |
| 20 jt | titik | 378 | 3,19 | 456 | 231 |
| 20 jt | quad 3 px | 90 | 11,90 | 456 | 231 |

## Adapter perangkat lunak (Microsoft Basic Render Driver / WARP, DX12)

| Titik | Gambar | FPS | p95 (ms) |
|---|---|---|---|
| 1 jt | titik | 7,3 | 168 |
| 1 jt | quad 2 px | 3,5 | 365 |
| 5 jt | titik | 1,0 | 700 |
| 5 jt | quad 2 px | 0,6 | 1685 |

WARP jalan tanpa galat, tetapi tidak layak untuk jutaan titik. Ini **bukan** wakil laptop dengan iGPU; WARP memakai CPU, di sini CPU 64 core.

## Pekerjaan latar

Thread kerja palsu mengirim progres lewat `mpsc`, memanggil `ctx.request_repaint()`, dan berhenti lewat `AtomicBool`.

| Titik | Thread kerja | FPS | p95 (ms) | p99 (ms) | maks (ms) | Batal sampai semua thread berhenti (ms) |
|---|---|---|---|---|---|---|
| 5 jt | 0 | 867 | 1,49 | 2,20 | 9,3 | - |
| 5 jt | 1 | 838 | 1,43 | 1,70 | 3,7 | 5,7 |
| 5 jt | 64 | 997 | 1,29 | 2,02 | 89,2 | 3,6 |
| 20 jt | 0 | 539 | 2,30 | 2,75 | 25,0 | - |
| 20 jt | 1 | 542 | 2,26 | 2,55 | 4,7 | 7,8 |
| 20 jt | 64 | 495 | 2,18 | 15,48 | 94,1 | 5,0 |
| 50 jt | 1 | 272 | 4,24 | 4,54 | 10,4 | 11,5 |

p95 datar. Dengan 64 thread sibuk ada lonjakan sampai sekitar 90 ms (jarang). Untuk kerja `rayon` sungguhan, sisakan 1–2 core untuk UI (saran, belum diukur).

## Aksesibilitas

- `cargo tree` menunjukkan `accesskit`, `accesskit_winit`, `accesskit_windows` aktif.
- UI Automation pada jendela yang berjalan menampilkan 14 elemen, antara lain RadioButton "Tinggi", "Intensitas", "Jalur", Slider "ukuran px (0 = titik)", dan Button "Jalankan pekerjaan".
- Area 3D tidak punya isi yang bisa dibaca. NVDA/Narrator belum diuji.

## Lisensi

`cargo-deny` tidak terpasang. Lisensi dicek dengan skrip atas `cargo metadata` terhadap daftar `allow` di `deny.toml` (dependensi normal dan build; dev tidak ikut).

- Dengan `default_fonts`: satu crate gagal, `epaint_default_fonts 0.38.1`, `(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0`. `OFL-1.1` dan `Ubuntu-font-1.0` tidak ada di daftar.
- Dengan `system_fonts` (tanpa `default_fonts`): **semua lolos** (Windows: 154 crate; semua target: 348 crate). Teks tampil benar dengan font sistem. Menambah crate `egui_system_font_provider` dan `fontique` (MIT atau Apache-2.0).
- Pilihan lain bila font harus seragam: tambah pengecualian per crate di `deny.toml`. Itu keputusan pemilik (AGENTS.md §14).

## Ukuran, build, dependensi

| Ukuran | `default_fonts` | `system_fonts` |
|---|---|---|
| Biner release (profil bawaan) | 13,56 MB | 13,42 MB |
| Biner release + `lto=fat`, `strip=symbols`, `codegen-units=1` | 12,22 MB | 11,98 MB |
| Waktu build bersih release | tidak diukur | 99 s |
| Waktu build bersih dev | tidak diukur | 90 s |
| Waktu build release LTO | 350 s | 385 s |
| Crate (normal, target Windows, unik) | 137 | 144 |

- Perintah `cargo tree -e normal --prefix none | sort -u | wc -l` (tanpa `--target`, baris duplikat `(*)` ikut terhitung) memberi 173 baris untuk varian `default_fonts` dan 184 untuk `system_fonts`.
- Profil diubah lewat variabel lingkungan; profil workspace tidak disentuh.
- MSRV eframe 1.95, toolchain repo 1.100.1: cocok.

## Rekomendasi

1. ADR-005: syarat spike terpenuhi di mesin dev. Lanjut dengan egui/eframe 0.38.1, dikunci.
2. Cara gambar: **quad instanced, default 2 px**. Titik 1 px jauh lebih murah tetapi meninggalkan celah yang terlihat; sediakan sebagai pilihan ukuran 0.
3. Batas tampil default: **5 juta titik**, bisa dinaikkan pengguna sampai 20 juta. Angka 5 juta adalah **asumsi** untuk GPU lemah, bukan hasil ukur; ukur di laptop penguji, lalu ubah. Di atas batas, tampilkan subsampel (LOD belum dibuat).
4. Fitur: `default-features = false`, `accesskit`, `system_fonts`, `wgpu_no_default_features`; wgpu `dx12` + `vulkan`. Pertimbangkan DX12 sebagai default Windows: memori lebih kecil di GPU, FPS titik lebih rendah daripada Vulkan.

## Catatan untuk implementasi nyata

- `NativeOptions::depth_buffer = 32`, pipeline sendiri memakai `Depth32Float`, `depth_write` aktif, `Less`. egui menghapus depth ke 1.0 tiap frame.
- Sumber daya GPU disimpan di `callback_resources`; `prepare` hanya menulis uniform.
- Matriks kamera dihitung dalam `f64` relatif terhadap target, baru dikonversi ke `f32`. Titik `f32` relatif origin: presisi sekitar 0,06 mm pada jarak 1 km dari origin.
- Warna RGB dari foto butuh 4 byte tambahan atau menggantikan `attr` (intensitas bisa di byte alfa).
- egui hanya menggambar saat diminta, jadi label FPS tidak bermakna saat diam.
- Potongan buffer per 4 juta titik menghindari `max_buffer_size`.

## Batas spike

- Orbit, pan, dan zoom dengan mouse tidak diuji otomatis (hanya matriks kamera yang punya test).
- Tidak ada LOD, octree, pemuatan LAS/LAZ, picking, atau penanganan perangkat GPU hilang.
- Tiap angka dari satu run 20 detik (kecuali 5 jt quad 2 px: dua run ulang).
