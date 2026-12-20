# Riset GUI: pilihan toolkit untuk RUSTATION v0.1

Tanggal riset: 2026-12-20. Bahan untuk ADR-005. Keputusan ada di tangan pemilik.

## Ringkasan

- Kebutuhan utama: formulir pengaturan, wizard, timeline, overlay progres, tugas panjang di luar thread UI, dan penampil point cloud 3D berjuta titik di Windows.
- Lima kandidat dibandingkan: egui/eframe, Slint, iced, Tauri (UI web), Bevy.
- egui/eframe paling cocok untuk v0.1: lisensi MIT atau Apache-2.0, rilis terbaru 5 hari lalu, AccessKit aktif di Windows, dan ada jalur resmi untuk menggambar wgpu kustom (`egui_wgpu::Callback`) yang bisa dipakai untuk point cloud.
- Slint adalah pesaing terdekat (aksesibilitas dan tampilan lebih "native"), tetapi lisensinya bercabang tiga dan satu cabang (Royalty-Free) bukan lisensi sumber terbuka. Ini berbenturan dengan pilihan lisensi proyek dan syarat penandatanganan kode gratis (lihat `lisensi.md` dan `distribusi-windows.md`).
- iced: aksesibilitas belum ada dan penulisnya menyebut perangkat lunaknya eksperimental. Tidak disarankan untuk v0.1.
- Tauri: matang untuk aplikasi biasa, tetapi penampil 3D harus ditulis di web (WebGL/WebGPU) dan menambah bahasa kedua (JS/TS). Bertentangan dengan prinsip "kecil dan sederhana".

## Temuan (dengan sumber)

| Aspek | egui / eframe | Slint | iced | Tauri | Bevy |
|---|---|---|---|---|---|
| Lisensi | MIT atau Apache-2.0 [1] | Royalty-Free (v2.0), GPLv3, atau komersial [2][3] | MIT [4] | MIT atau MIT/Apache-2.0 (logo CC-BY-NC-ND) [5] | asumsi (tidak dibuka) |
| Versi terakhir | 0.38.1, 2026-12-15 [6] | v1.19.1, 2026-11-24 [7] | 0.14.0, 2025-12-07 [8] | v3.0.0-alpha.7, 2026-12-13 [9] | v0.20.1, 2026-10-28 [10] |
| Aktivitas | Aktif; README memperingatkan perubahan yang mematahkan API di tiap rilis [1] | Aktif (rilis November 2026) | Rilis stabil terakhir setahun lalu; repo ramai (32,3 ribu bintang) [4] | Seri 3.x masih alpha [9] | Rilis Oktober 2026 |
| Windows | Didukung langsung lewat wgpu [1] | Windows, macOS, Linux, dan lainnya [2] | Vulkan, Metal, DX12 lewat wgpu, ada fallback perangkat lunak [4] | Windows 10 ke atas, memakai WebView2 [5][11] | asumsi |
| Aksesibilitas | AccessKit selalu aktif sejak 0.34, ditingkatkan di 0.37; platform asli Windows dan macOS [1][12] | Fitur `accessibility` memakai crate `accesskit` (opsional) di backend winit [13]; dokumentasi resminya tidak berhasil dibuka | Issue #552 masih terbuka sejak Oktober 2020; belum digabung [14] | Mengikuti mesin web (WebView2); asumsi, tidak diverifikasi | asumsi |
| Jalur 3D | `egui_wgpu::Callback` + `CallbackTrait` (`prepare`/`paint`) di dalam render pass egui [15][16] | `set_rendering_notifier` dan modul `wgpu_29`/`wgpu_30`, keduanya di balik fitur "unstable" [17] | Widget `shader` (wgpu) dengan `Program`/`Primitive`/`Pipeline` [18] | Tidak ada jalur Rust; harus WebGL/WebGPU di web. Contoh renderer: Potree (WebGL, 18 miliar titik di demo CA13; lisensinya tidak terbaca) [19] | Mesin 3D lengkap; asumsi tidak dibuka |
| Tugas latar | `Context::request_repaint` boleh dipanggil dari luar thread UI; `Context` murah di-clone dan Send+Sync [20] | `slint::invoke_from_event_loop` untuk mengirim hasil dari thread kerja [17] | asumsi (pola `Task`/`Subscription`, tidak dibuka) | Perintah async di sisi Rust, tidak diverifikasi | asumsi |
| Ukuran biner | Tidak diukur; asumsi: satu biner tunggal | Tidak diukur | Tidak diukur | Halaman resmi menyebut "sangat kecil" tanpa angka; tips profil rilis ada [21] | Tidak diukur |

Catatan penting per toolkit:

- **egui**: contoh resmi `custom3d_wgpu` menunjukkan pola: pipeline dan buffer disimpan di `callback_resources`, `prepare` menulis uniform, `paint` menggambar ke render pass egui [16]. Untuk jutaan titik, buffer titik dibuat sekali lalu hanya uniform kamera yang diperbarui tiap frame. Itu rancangan kami (asumsi), bukan klaim dokumentasi. Toolkit ini juga punya `egui::EmbeddedView` sejak 0.38 untuk menyematkan UI asli [12].
- **egui, wgpu**: halaman `egui_wgpu` 0.38.1 menaut ke wgpu 30.0.0 [15]. Konsekuensi: kode shader kami terikat versi wgpu yang dibawa egui.
- **egui, MSRV**: changelog menyebut MSRV naik dari 1.92 ke 1.95 pada 0.36.0 [12]. Pin toolchain di repo.
- **Slint, lisensi** (kutipan tepat): "Royalty-free License: free for building proprietary desktop, mobile, or web apps"; "GNU GPLv3: free for open source embedded, desktop, mobile, or web apps"; "Commercial license: for proprietary embedded..." [2]. Royalty-Free versi 2.0 mewajibkan salah satu: widget `AboutSlint` di layar About yang bisa dicapai dari menu teratas, atau lencana atribusi di halaman web publik. Lisensi itu tidak mengizinkan pemakaian di sistem tertanam, tidak mengizinkan distribusi Slint tanpa aplikasi, dan tidak mengizinkan distribusi aplikasi yang membuka API Slint [3].
- **iced**: README menyatakan "Iced is currently experimental software" [4].
- **Tauri**: WebView2 sudah terpasang di Windows 10 (sejak 1803) dan yang lebih baru, menurut panduan prasyarat [11]. Pembangun MSI memerlukan VBSCRIPT [11]. Pembungkus MSI/NSIS bawaan ada [5].
- **AccessKit**: lisensi Apache-2.0 atau MIT; adaptor Windows memakai UI Automation; status "rough feature parity", belum semua jenis elemen tercakup [22]. Artinya pembaca layar di egui akan berguna, tetapi belum setara aplikasi native penuh (asumsi, perlu diuji dengan NVDA atau Narrator).

## Opsi

| Opsi | Kelebihan | Kekurangan |
|---|---|---|
| A. egui/eframe + wgpu callback | Satu bahasa (Rust); lisensi permisif; titik masuk 3D yang jelas; AccessKit Windows; cepat membuat formulir | Immediate-mode: layout kompleks (timeline, wizard) ditulis manual; API sering patah antarversi; tampilan kurang "native" |
| B. Slint | Bahasa deklaratif `.slint` terpisah dari logika; AccessKit opsional; rilis stabil 1.x | Lisensi: GPLv3 memaksa proyek GPL; Royalty-Free bukan sumber terbuka dan menuntut atribusi; integrasi wgpu masih "unstable"; satu bahasa tambahan |
| C. iced | MIT; widget `shader` untuk wgpu | Tanpa aksesibilitas; eksperimental; rilis stabil terakhir 12 bulan lalu |
| D. Tauri + web | UI web kaya; ekosistem luas | Dua bahasa dan dua rantai alat; penampil 3D di web; beban WebView2; Tauri 3 masih alpha |
| E. Bevy | Mesin 3D kuat | Bukan toolkit formulir; terlalu berat untuk wizard dan pengaturan (asumsi) |

## Rekomendasi

Untuk v0.1: **egui/eframe (Opsi A)**.

1. Satu bahasa, satu biner, lisensi permisif; selaras dengan prinsip sederhana dan dengan ADR lisensi apa pun.
2. Tugas panjang: jalankan di thread kerja (`std::thread` atau `rayon`), kirim progres lewat kanal (`std::sync::mpsc`), panggil `ctx.request_repaint()` dari thread kerja [20]. UI hanya membaca status. Overlay progres dan tombol Batal ditangani dengan flag atomik.
3. Penampil: satu widget kustom dengan `egui_wgpu::Callback`; titik dimuat per tile atau LOD dari file LAS/LAZ, bukan seluruhnya.
4. Mitigasi risiko: pin versi egui, tulis lapisan tipis antara logika aplikasi dan egui (cukup pemisahan crate `gui` dari `cli`), dan uji dengan NVDA/Narrator sebelum v0.1.
5. Spike kecil sebelum ADR final (cabang `spike/gui-pointcloud`): gambar 5 juta titik dengan callback, ukur FPS dan memori. Angka ini belum ada; jangan dianggap hasil.

Pesaing cadangan bila spike gagal atau aksesibilitas tidak memadai: Slint, dengan syarat pemilik menerima lisensi GPLv3 atau Royalty-Free.

## Pertanyaan terbuka

1. Apakah proyek akan berlisensi sumber terbuka? Jawabannya menentukan apakah Slint (GPLv3 atau Royalty-Free) layak.
2. Seberapa penting pembaca layar bagi penguji beta? Bila tidak ada pengguna tunadaksa, risiko AccessKit yang belum lengkap lebih kecil.
3. Bahasa UI (Indonesia/Inggris) dan mekanisme teks (AGENTS.md §4): egui tidak punya sistem i18n bawaan yang saya verifikasi (asumsi).
4. Jumlah titik target interaktif (mis. 10 juta?) dan GPU minimal penguji.
5. Ukuran biner dan waktu kompilasi tidak diukur; perlu diukur di spike.
6. Apakah halaman AccessKit/Slint resmi mendukung klaim "accessibility di Windows" untuk Slint? Dokumentasi resminya tidak berhasil dibuka (404).

## Sumber

1. https://github.com/emilk/egui
2. https://github.com/slint-ui/slint
3. https://slint.dev/legal/royalty-free/ dan https://slint.dev/legal/
4. https://github.com/iced-rs/iced
5. https://github.com/tauri-apps/tauri
6. https://api.github.com/repos/emilk/egui/releases/latest
7. https://api.github.com/repos/slint-ui/slint/releases/latest
8. https://api.github.com/repos/iced-rs/iced/releases/latest
9. https://api.github.com/repos/tauri-apps/tauri/releases?per_page=8
10. https://api.github.com/repos/bevyengine/bevy/releases/latest
11. https://v2.tauri.app/start/prerequisites/
12. https://raw.githubusercontent.com/emilk/egui/main/CHANGELOG.md (hanya 100.000 karakter pertama dibaca)
13. https://api.github.com/repos/slint-ui/slint/contents/internal/backends/winit/Cargo.toml
14. https://github.com/iced-rs/iced/issues/552
15. https://docs.rs/egui_wgpu/latest/egui_wgpu/struct.Callback.html
16. https://github.com/emilk/egui/blob/main/crates/egui_demo_app/src/apps/custom3d_wgpu.rs
17. https://docs.rs/slint/latest (dibuka sebagai https://docs.slint.dev/latest/docs/rust/slint/)
18. https://docs.rs/iced/latest/iced/widget/shader/index.html
19. https://github.com/potree/potree
20. https://docs.rs/egui/latest/egui/struct.Context.html (hanya 100.000 karakter pertama dibaca)
21. https://v2.tauri.app/concept/size/
22. https://github.com/AccessKit/accesskit
