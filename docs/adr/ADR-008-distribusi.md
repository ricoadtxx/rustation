# ADR-008 — Distribusi Windows

- Status: diterima (2026-12-20)
- Tanggal: 2026-12-20
- Pengambil keputusan: pemilik

## Konteks

v0.1 harus bisa dijalankan oleh penguji beta non-developer di Windows (ROADMAP v0.1 langkah 7). Rilis membawa RTKLIB-EX (ADR-002). Riset: [distribusi-windows.md](../research/distribusi-windows.md).

Fakta utama:
- `dist` (cargo-dist) 0.34.0, `MIT OR Apache-2.0`. Ia membangkitkan zip, checksum SHA-256, MSI (WiX v3, yang sudah deprecated), dan workflow rilis GitHub Actions. Opsi `include` bisa memasukkan berkas tambahan ke arsip.
- Biner tanpa tanda tangan memicu peringatan SmartScreen. Smart App Control di Windows 11 bisa memblokirnya. Sertifikat EV tidak lagi otomatis melewati SmartScreen.
- SignPath Foundation gratis untuk sumber terbuka dengan syarat ketat. Azure Artifact Signing berbayar dan punya syarat wilayah. Indonesia tidak tercantum di daftar yang terbaca.

## Opsi

1. Zip + `.sha256` lewat `dist`, tanpa tanda tangan.
2. Zip + MSI lewat `dist` (WiX v3), tanpa tanda tangan.
3. Opsi 1 atau 2 + SignPath Foundation.
4. Opsi 1 atau 2 + Azure Artifact Signing.
5. Inno Setup atau NSIS.

## Keputusan yang diusulkan

- v0.1: **opsi 1**. Arsip zip berisi `rustation.exe` (CLI), aplikasi GUI, `convbin.exe` dan `rnx2rtkp.exe` RTKLIB-EX, notice lisensi RTKLIB (`license.txt` dari repo sumber, karena zip rilis RTKLIB-EX tidak memuatnya), berkas notice pihak ketiga, dan berkas `.sha256`. Dibangun oleh `dist` di GitHub Actions saat tag dibuat. Tag rilis hanya dibuat oleh pemilik (AGENTS.md §13, §14).
- Catatan rilis menjelaskan peringatan SmartScreen dan cara mencocokkan hash.
- MSI ditambahkan hanya bila penguji membutuhkannya.
- Penandatanganan kode ditunda sampai ada pengguna di luar penguji beta. SignPath Foundation dipertimbangkan bila lisensi proyek dan semua dependensinya memenuhi syarat OSI.

## Konsekuensi

- Biaya nol dan beban kerja paling kecil.
- Penguji harus melewati peringatan SmartScreen. Kalau Smart App Control aktif, biner bisa diblokir; ini perlu dicek di mesin penguji.
- Mekanisme tag dan workflow rilis di AGENTS.md §13 diisi saat ADR ini diterima.

## Pertanyaan untuk pemilik

- Apakah mesin penguji memakai Windows 11 dengan Smart App Control aktif?
- Di negara mana pemilik atau badan penerbit berdomisili (menentukan kelayakan penandatanganan berbayar)?
- Arsitektur target cukup x86_64?
