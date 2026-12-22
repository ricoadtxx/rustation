# 2026-12-22: langkah 8a, dialog berkas dan beranda

- Tujuan: GUI setara prototipe ys2las; 8a = pemilih berkas dan beranda.
- Selesai: `rfd` (ADR-015), tombol "Pilih..." di semua kolom jalur, dialog dibuka dari `logic`; beranda dengan kartu, menu "...", formulir proyek baru dari nama + lokasi; seret berkas penerbangan = foldernya.
- Diuji di jendela asli lewat UI Automation (menekan tombol menurut nama aksesibilitas): menu, formulir, proyek, dialog, 1200x760 dan 900x700.
- Review silang: Opus low (Gemini 0%). 5 temuan ringan: 4 diperbaiki, 1 dicatat di SPEC (Documents yang dialihkan).
- Data: sample2 dengan trajektori sendiri lewat aplikasi: 16 jalur, 179,5 juta titik, 98,9 % berwarna, RMSE strip 0,149 menjadi 0,119 m, 2276 s.
- Belum: dialog OS tidak dibuka dalam uji; perilaku macOS/Linux hanya dari sumber `rfd`.
- Berikut: 8b (segmen dan `--lines`), 8e-CLI (`convert`, laporan SBET), lalu 8c.
