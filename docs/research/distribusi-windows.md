# Riset distribusi Windows

Tanggal riset: 2026-12-20. Bahan untuk ADR-008 (dan ADR-002 untuk soal RTKLIB). Keputusan ada di tangan pemilik.

## Ringkasan

- Untuk v0.1 dengan satu penguji beta, cukup **arsip zip + berkas `.sha256`** yang dihasilkan `dist` (cargo-dist) di GitHub Actions. Tambah MSI hanya bila penguji butuh penginstal.
- `dist` terbaru v0.34.0 (2026-11-02); ia membuat zip, checksum SHA-256, MSI (lewat WiX v3), dan workflow rilis GitHub sekaligus.
- Biner tanpa tanda tangan memicu peringatan SmartScreen "Windows protected your PC"; pengguna harus memilih "Run anyway". Sertifikat EV tidak lagi melewati SmartScreen. Reputasi dibangun dari jumlah unduhan, per berkas bila tidak ditandatangani.
- Penandatanganan: SignPath Foundation (gratis untuk sumber terbuka, syarat ketat) atau Azure Artifact Signing (berbayar, syarat wilayah). Keduanya bukan keharusan di v0.1.
- Membundel RTKLIB (BSD-2-Clause) diperbolehkan; syaratnya mencantumkan hak cipta, daftar syarat, dan disclaimer di dokumentasi yang menyertai biner.

## Temuan (dengan sumber)

### Alat pengemasan

| Alat | Lisensi / biaya | Catatan | Sumber |
|---|---|---|---|
| dist (dulu cargo-dist) v0.34.0 | Apache-2.0 atau MIT | Membangun arsip, installer, manifes, dan menghasilkan `release.yml` GitHub (plan, build, host, publish, announce). Installer: shell, powershell, npm, homebrew, msi | [1][2][3] |
| dist: MSI | WiX v3 diperlukan (v4 belum didukung); butuh mesin Windows; GitHub CI sudah memiliki WiX v3; `authors` di Cargo.toml wajib | Terpasang ke `%ProgramFiles%`, masuk PATH, muncul di "Add or remove programs"; file `main.wxs` bisa dikelola atau diubah manual | [4] |
| dist: opsi `include` | | Daftar berkas/folder tambahan yang disalin ke akar arsip dan installer; tanpa glob. Cocok untuk menaruh `rnx2rtkp.exe`, `convbin.exe`, dan NOTICE | [5] |
| dist: checksum | | Tiap arsip mendapat `.sha256`; sejak 0.24.0 juga satu berkas gabungan (mis. `sha256.sum`) | [6] |
| cargo-wix | MIT atau Apache-2.0 | Mendukung WiX v3.14.1 (bawaan) dan v4+; butuh Rust 1.88+; Windows SDK hanya untuk penandatanganan | [7] |
| WiX Toolset | Halaman resmi memuat "Open Source Maintenance Fee"; v3 ditandai deprecated. Isi dan nominal biaya tidak berhasil saya baca | Periksa sebelum memilih WiX v4+ | [8] |
| Inno Setup 7.1.1 (2026-10-28) | Lisensi sendiri; teks lisensi mengizinkan pemakaian untuk tujuan apa pun termasuk komersial; pembuat meminta pengguna komersial membeli lisensi | Satu EXE, mode admin/non-admin, mendukung berkas yang ditandatangani | [9][10] |
| NSIS | Sebagian besar zlib/libpng; modul kompresi bzip2 dan LZMA (CPL 1.0, dengan pengecualian tautan) | Dipakai juga oleh bundler Tauri | [11][12] |
| Zip + `.sha256` | Tanpa alat tambahan | Tanpa pemasangan, tanpa entri uninstall; pengguna mengekstrak sendiri | [6] |

### Membundel RTKLIB

- Fork `rtklibexplorer/RTKLIB` (demo5): `license.txt` menyatakan BSD 2-clause, hak cipta 2007-2020 T. Takasu. Penjualan atau pemakaian di produk komersial dan non-komersial diizinkan. Distribusi biner wajib mereproduksi hak cipta, daftar syarat, dan disclaimer di dokumentasi/bahan yang menyertai [13].
- Catatan di berkas yang sama: biner pendamping atau pustaka bersama untuk Windows tunduk pada lisensi aslinya; versi sampai 2.4.1 berlisensi GPLv3 [13].
- Repo hulu `tomojitakasu/RTKLIB`: readme menyebut BSD 2-clause "plus two additional exclusive clauses" yang tidak diuraikan di halaman yang saya baca, dan hak cipta 2007-2013; versi sampai 2.4.1 GPLv3 [14]. Teks klausul tambahan itu belum saya baca. Harus dibaca penuh sebelum ADR-002 memilih sumber RTKLIB.
- Rilis fork: RTKLIB-EX 2.5.1 (2026-06-22, berkas `RTKLIB_EX_2.5.1.zip`), 2.5.0 (2025-07-20) [15].
- Saran praktis: bangun `rnx2rtkp` dan `convbin` dari sumber di CI, simpan di `third_party/`, sertakan `LICENSE-RTKLIB.txt` di arsip lewat opsi `include`.

### Tanda tangan kode dan SmartScreen

| Aspek | SignPath Foundation | Azure Artifact Signing (dulu Trusted Signing) |
|---|---|---|
| Biaya | Gratis untuk proyek sumber terbuka yang lolos [16] | Mulai dari $9,99 per bulan menurut halaman SmartScreen Microsoft [17]; halaman harga tidak menampilkan angka (placeholder) [18]. Kuota: Basic 5.000 tanda tangan/bulan, Premium 100.000 [18] |
| Syarat | Semua komponen berlisensi OSI tanpa dual-licensing komersial; tanpa kode proprietary; dipelihara aktif dan sudah dirilis; hanya karya sendiri (biner hulu tidak ditandatangani, hanya boleh disertakan); MFA seluruh tim; halaman "Code signing policy" publik; persetujuan manual tiap rilis; SignPath berhak menolak [16] | Langganan Azure berbayar (tidak untuk akun gratis/trial/sponsor) [19]; validasi identitas 1-30 hari kerja [20]; organisasi: AS, Kanada, UE, Inggris, Australia, Selandia Baru, Jepang, Korea Selatan, Singapura, Swiss, Norwegia, Israel; individu hanya di AS atau Kanada [20] |
| Integrasi | Layanan SignPath (tidak dibuka lebih jauh) | `dist` punya opsi `azure-windows-sign`; juga `ssldotcom-windows-sign` (ssl.com), hanya target x86_64 [5] |
| Hasil di SmartScreen | Mengikuti aturan umum di bawah | Peringatan tetap muncul sampai reputasi terkumpul; tanpa batas pasti, "beberapa minggu dan ratusan instalasi bersih" [21] |

Aturan SmartScreen (Microsoft) [21]:
- Dua sinyal: reputasi penerbit (sertifikat) dan reputasi hash berkas.
- Tanpa tanda tangan: peringatan "Windows protected your PC"; pengguna harus memilih "Run anyway"; kebijakan perusahaan bisa melarang total. Reputasi diulang dari nol tiap versi.
- Sertifikat OV/EV: tetap ada peringatan sampai reputasi terkumpul; EV tidak lagi melewati SmartScreen.
- Windows 11 dengan Smart App Control dapat memblokir berkas tanpa tanda tangan yang tidak punya reputasi positif.
- Jalur tanpa peringatan hanya lewat Microsoft Store.

### Workflow GitHub Actions

- `dist init` membuat `.github/workflows/release.yml` (plan, build, host, publish, announce) yang membuat atau mengedit GitHub Release dan mengunggah artefak [2]. Itu cukup; tidak perlu menulis workflow sendiri.
- Opsi atestasi artefak GitHub bersifat eksperimental dan mati secara bawaan [5].
- Kebijakan AGENTS.md §14: pembuatan atau pendorongan tag rilis memerlukan persetujuan pemilik; sesuai dengan pemicu `dist` (push tag).

## Opsi

| Opsi | Biaya | Pengalaman penguji | Beban kerja |
|---|---|---|---|
| 1. Zip + sha256 (dist), tanpa tanda tangan | Nol | Ekstrak, klik kanan, "Run anyway" | Terendah |
| 2. Zip + MSI (dist, WiX v3) tanpa tanda tangan | Nol | Penginstal biasa, tetap ada peringatan | Rendah; WiX v3 deprecated |
| 3. Opsi 1 atau 2 + SignPath Foundation | Nol, bila lolos syarat (lisensi OSI penuh) | Penerbit terverifikasi; peringatan mungkin tetap muncul di awal | Sedang (kebijakan, MFA, persetujuan rilis) |
| 4. Opsi 1 atau 2 + Azure Artifact Signing | Berbayar tiap bulan; syarat wilayah | Sama seperti 3 | Sedang; tergantung negara pemilik |
| 5. Inno Setup atau NSIS | Nol (Inno meminta lisensi komersial untuk pengguna komersial) | Penginstal klasik | Skrip tambahan di luar dist |

## Rekomendasi

1. v0.1: **Opsi 1** (zip + `.sha256` + berkas notice RTKLIB lewat `include`), dengan `dist` dan workflow rilis GitHub. Beritahu penguji soal peringatan SmartScreen di catatan rilis dan sertakan hash yang bisa dibandingkan.
2. Tambah MSI hanya bila penguji menolak zip. Karena WiX v3 deprecated dan dukungan v4 di `dist` belum ada [4], ini keputusan yang perlu dipantau.
3. Tanda tangan: tunda hingga ada pengguna di luar penguji. Pilih SignPath Foundation bila lisensi proyek dan seluruh dependensi memenuhi syarat OSI (ini berkaitan dengan pilihan GUI dan lisensi); pilih Azure Artifact Signing hanya bila domisili pemilik/organisasi ada di daftar negara.
4. Sebelum rilis pertama: selesaikan ADR-002 (sumber RTKLIB: hulu atau demo5) dan baca penuh klausul tambahan lisensi hulu.

## Pertanyaan terbuka

1. Di negara mana pemilik atau badan penerbit berdomisili? (Menentukan kelayakan Azure Artifact Signing; Indonesia tidak ada dalam daftar yang saya baca, tetapi domisili pemilik tidak saya ketahui.)
2. Apakah penguji menggunakan Windows 11 dengan Smart App Control aktif? Itu dapat memblokir biner tanpa tanda tangan.
3. Apakah RTKLIB dibundel sebagai proses eksternal atau FFI (ADR-002)? Ini menentukan apakah `rnx2rtkp.exe` ikut di arsip.
4. Apa isi tepat "dua klausul eksklusif tambahan" di lisensi RTKLIB hulu?
5. Biaya WiX v4+ ("Open Source Maintenance Fee") dan nominal harga Azure Artifact Signing tidak terverifikasi.
6. Arsitektur CPU target: hanya x86_64 (opsi ssl.com hanya mendukung x86_64) atau juga ARM64?

## Sumber

1. https://api.github.com/repos/axodotdev/cargo-dist/releases/latest
2. https://github.com/axodotdev/cargo-dist
3. https://axodotdev.github.io/cargo-dist/book/installers/index.html
4. https://axodotdev.github.io/cargo-dist/book/installers/msi.html
5. https://axodotdev.github.io/cargo-dist/book/reference/config.html
6. https://axodotdev.github.io/cargo-dist/book/artifacts/checksums.html
7. https://github.com/volks73/cargo-wix
8. https://docs.firegiant.com/wix/using-wix/ (dialihkan dari https://wixtoolset.org/docs/intro/)
9. https://jrsoftware.org/isinfo.php
10. https://jrsoftware.org/files/is/license.txt
11. https://nsis.sourceforge.io/NSIS_License gagal dibuka (404); isi diambil dari https://nsis.sourceforge.io/License
12. https://github.com/tauri-apps/tauri (menyebut bundler NSIS dan WiX)
13. https://raw.githubusercontent.com/rtklibexplorer/RTKLIB/demo5/license.txt
14. https://raw.githubusercontent.com/tomojitakasu/RTKLIB/master/readme.txt
15. https://api.github.com/repos/rtklibexplorer/RTKLIB/releases?per_page=4
16. https://signpath.org/terms
17. https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation (bagian Artifact Signing)
18. https://azure.microsoft.com/pricing/details/artifact-signing/
19. https://learn.microsoft.com/en-us/azure/artifact-signing/faq
20. https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart
21. https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/smartscreen-reputation
