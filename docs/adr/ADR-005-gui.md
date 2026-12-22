# ADR-005 — Framework GUI

- Status: diterima (2026-12-20); syarat spike penampil terpenuhi di mesin dev (2026-12-22)
- Tanggal: 2026-12-20
- Pengambil keputusan: pemilik

## Konteks

Aplikasi desktop v0.1 butuh beranda proyek, impor banyak penerbangan, timeline per jalur, wizard, formulir pengaturan, overlay progres dengan pekerjaan panjang di luar thread UI, dan penampil point cloud 3D berjuta titik. Penggunanya surveyor di Windows. Riset: [gui.md](../research/gui.md).

Fakta utama (versi dan lisensi dicek ulang di crates.io, 2026-12-20):
- egui/eframe 0.38.1, `MIT OR Apache-2.0`. AccessKit aktif di Windows. Jalur 3D resmi tersedia lewat `egui_wgpu::Callback`.
- Slint 1.19.1, `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`. Cabang royalty-free bukan lisensi sumber terbuka dan mewajibkan atribusi.
- iced: belum ada aksesibilitas, dan penulisnya menyebutnya eksperimental.
- Tauri: penampil 3D harus ditulis di web, sehingga ada bahasa dan rantai alat kedua.

## Opsi

1. egui/eframe + widget wgpu kustom.
2. Slint (bergantung pada pilihan lisensi proyek).
3. iced.
4. Tauri + UI web.

## Keputusan yang diusulkan

Opsi 1: **egui/eframe**, dengan syarat spike penampil lulus sebelum v0.1 langkah 7:
- Spike `spike/gui-pointcloud`: gambar minimal 5 juta titik lewat `egui_wgpu::Callback`, lalu ukur FPS, memori, dan ukuran biner.
- Pekerjaan panjang berjalan di thread kerja. Progres dikirim lewat kanal, dan `ctx.request_repaint()` dipanggil dari thread kerja. Pembatalan memakai flag atomik.
- Logika aplikasi tidak bergantung pada egui. Crate `gui` hanya lapisan tampilan di atas crate inti, sama seperti `cli`.
- Pembaca layar (NVDA/Narrator) diuji sebelum v0.1.

Cadangan bila spike gagal: Slint, asalkan lisensinya cocok dengan ADR-007.

## Hasil spike dan rincian (2026-12-22)

Angka lengkap: [spike-gui.md](../research/spike-gui.md). Rincian di bawah diputuskan di bawah mandat otonom pemilik.

- **Lulus di mesin dev:** 5 juta titik pada 314 FPS dan 50 juta pada 38 FPS (kotak 2 px, RTX 4090). GPU lemah belum diukur; ukur di laptop penguji beta.
- **Dependensi:** `eframe` 0.38 (`default-features = false`; `accesskit`, `system_fonts`, `wgpu_no_default_features`), `wgpu` 30 (`std`, `parking_lot`, `dx12`, `vulkan`, `wgsl`), dan `bytemuck` 1. Di Linux `winit` 0.30 disebut langsung hanya untuk fitur `wayland-dlopen` dan `wayland-csd-adwaita` (sudah menjadi dependensi `eframe`). Lisensi semuanya ada di daftar `deny.toml`. Font bawaan egui tidak dipakai karena lisensinya tidak ada di daftar itu.
- **Clipboard (7b):** fitur `clipboard` eframe diaktifkan, supaya jalur yang disalin dari Explorer bisa ditempel. Ia menambah `arboard` dan turunannya (MIT atau Apache-2.0), di Linux juga `smithay-clipboard`. Di Windows ia membawa `clipboard-win` dan `error-code` berlisensi BSL-1.0 (permisif, kompatibel GPL), yang ditambahkan ke daftar `deny.toml` pada 2026-12-22 (AGENTS.md §14, di bawah mandat otonom pemilik).
- **Batas tampil:** 5 juta titik secara bawaan, bisa dinaikkan sampai 20 juta. Titik di atas batas disubsampel. Angka 5 juta adalah asumsi untuk GPU lemah.
- **Pipeline dijalankan sebagai proses anak:** GUI memanggil biner `rustation` yang ada di folder yang sama, bukan menyalin alur `process`, `ppk`, dan `sbet`. UI tidak bisa terkunci atau ikut mati bila pipeline gagal, pembatalan berarti menghentikan proses, dan GUI selalu memberi hasil yang sama dengan CLI. Alternatif yang ditolak: memindahkan alur itu ke crate bersama, karena perubahannya besar tanpa manfaat bagi pengguna v0.1.

## Konsekuensi

- Satu bahasa dan satu biner, dengan lisensi permisif yang cocok untuk semua opsi ADR-007.
- egui bersifat immediate-mode: layout kompleks (timeline, wizard) ditulis manual, dan API-nya sering berubah antarversi. Versi dikunci.
- Bahasa UI dan mekanisme teks pesan (AGENTS.md §4) masih perlu ADR sendiri sebelum string UI pertama ditulis.

## Pertanyaan untuk pemilik

- Setuju egui/eframe sebagai pilihan awal dengan syarat spike penampil? Atau tunda ADR ini sampai spike selesai?
- Bahasa UI: Indonesia, Inggris, atau keduanya?
- Target jumlah titik interaktif dan GPU minimal di mesin penguji beta.
