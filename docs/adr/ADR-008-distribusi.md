# ADR-008 — Distribusi Windows

- Status: diterima (2026-12-20); direvisi 2026-12-22 dan 2026-12-24 (lihat Revisi)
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

## Revisi 2026-12-22: `dist` tidak dipakai

`dist` membuat satu arsip per paket dan tidak bisa menaruh biner dua paket dalam satu arsip (issue #2408 di repo cargo-dist masih terbuka), sedangkan `rustation-gui.exe` harus berada di samping `rustation.exe`. Karena itu kita memakai workflow kecil sendiri: `.github/workflows/release.yml` dan `dist/package.ps1`. Hasilnya tetap sama dengan keputusan di atas: zip + `.sha256`, tanpa tanda tangan, dibangun saat tag `vX.Y.Z`, dan dipublikasikan oleh pemilik (workflow hanya membuat draft release).

Rincian:

- Runtime C ditautkan statis (`+crt-static`), sehingga program tidak membutuhkan Visual C++ Redistributable. Skrip memeriksa tabel impor kedua exe.
- Lisensi pihak ketiga (`THIRD-PARTY.html`) dibuat dengan `cargo-about` 0.9.3 (Embark, `MIT OR Apache-2.0`), alat build di CI, bukan dependensi program. Daftar lisensi yang diterima (`dist/about.toml`) harus termasuk dalam `deny.toml`.
- `dist/LICENSE-RTKLIB.txt` adalah salinan utuh `license.txt` dari tag `v2.5.1` RTKLIB-EX.
- RTKLIB diunduh dengan URL dan hash terkunci lewat `dist/get-rtklib.ps1`, juga dipakai `ci.yml`.

## Revisi 2026-12-24: installer di samping zip

Pemilik menilai folder dari zip tidak praktis dan memilih installer (opsi 5, Inno Setup). Alternatif yang ditolak: satu exe yang mengekstrak RTKLIB dan `rustation.exe` saat dijalankan, karena perilaku itu lebih mudah dicurigai antivirus.

- `dist/installer.iss` membungkus folder yang sama dengan isi zip menjadi `rustation-<versi>-setup.exe`. Zip tetap diterbitkan untuk pemakaian tanpa pemasangan.
- Dipasang per pengguna tanpa hak admin (`{localappdata}\Programs\RUSTATION`), dengan entri Start Menu dan ikon desktop opsional. Folder tujuan tidak bisa dipilih di wizard, supaya berkas lain dengan nama sama tidak tertimpa. Versi baru dipasang di atas versi lama lewat `AppId` yang tetap.
- Uninstall menghapus program dan pendaftaran `.rstn` (ADR-016) hanya bila pendaftaran itu menunjuk ke salinan yang dihapus. Proyek, hasil, dan pengaturan tidak disentuh.
- Inno Setup 6 berlisensi sendiri yang permisif (boleh untuk tujuan apa pun, termasuk komersial). Ia alat build, bukan dependensi program, dan sudah terpasang di runner `windows-latest` GitHub (6.7.1). Tidak menyediakan bahasa Indonesia secara resmi, jadi teks installer berbahasa Inggris.
- Tetap tanpa tanda tangan: peringatan SmartScreen berlaku juga untuk installer.
- `dist/smoke-installer.ps1` memasang, memeriksa, dan menghapus di CI.

## Pertanyaan untuk pemilik

- Apakah mesin penguji memakai Windows 11 dengan Smart App Control aktif?
- Di negara mana pemilik atau badan penerbit berdomisili (menentukan kelayakan penandatanganan berbayar)?
- Arsitektur target cukup x86_64?
