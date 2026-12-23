# AGENTS.md — Aturan Bersama Semua Agen (Claude Code, Gemini)

Sumber kebenaran tunggal. CLAUDE.md dan GEMINI.md hanya mengimpor file ini.
Bagian bertanda `TODO` diisi setelah riset (Tahap 0) dan ADR selesai. Jangan menebak nilainya.

## 1. Proyek
- Nama: **RUSTATION** (identifier: `rustation`). Lisensi: GPL-3.0 (`GPL-3.0-only`, ADR-007).
- Tujuan: aplikasi desktop dan CLI yang mengubah data lapangan LiDAR UAV YellowScan (Qube 640, Hesai XT32M2X) menjadi point cloud LAS/LAZ yang terkoreksi: parser, trajektori (PPK + INS), georeferensi, strip adjustment, dan pewarnaan RGB dari foto udara.
- Platform: Windows lebih dulu. Satu basis kode. Platform dev utama: Windows x86_64, MSVC (ADR-001).
- Pelaksana: 1 manusia (pemilik, pengambil keputusan) + agen AI. Penguji beta: seorang surveyor (v0.1).
- Lingkup v0.1: seluruh alur dari file mentah sampai LAS berwarna, lewat CLI dan aplikasi desktop (ROADMAP.md). Kualitas warna lanjutan masuk v0.2.
- Strategi: proyek Rust baru dari nol (ADR-000). Prototipe Python lama ada di luar repo ini; ia hanya prior art. Tidak ada target paritas dan tidak ada golden file darinya. Fitur masuk hanya lewat milestone di `ROADMAP.md`.
- Kebenaran dasar bersifat eksternal: keluaran CloudStation pada penerbangan yang sama, titik kontrol (GCP), dan dokumentasi format vendor.
- Clean-room: jangan salin kode, SDK, aset, atau biner milik vendor atau CloudStation. Format dipahami dari dokumentasi publik dan data uji.
- Status: v0.1 langkah 0 (scaffold workspace). Tahap 0 menunggu angka acuan CloudStation (exit #3).

## 2. Prinsip (urutan prioritas)
1. Benar dan presisi sebelum cepat. Kesalahan kecil di waktu, frame koordinat, atau tanda sudut merusak seluruh point cloud.
2. Reuse library matang sebelum menulis sendiri (lihat §5).
3. Sederhana, kecil, mudah dipahami. Kebenaran dijaga oleh test otomatis, validasi terhadap CloudStation/GCP, review silang agen lain (§12), dan uji beta. Ringkasan PR wajib bisa dipahami pemilik.
4. Setiap perilaku punya test otomatis. Tanpa test, fitur dianggap belum ada.
5. Jangan mengarang. Fakta format sensor, API library, atau angka validasi harus bersumber dari dokumentasi, data, atau pengukuran. Jika tidak tahu, baca, cari sumber, atau tanya manusia.

## 3. Stack
- Bahasa: Rust (ADR-001), Cargo workspace.
- PPK: RTKLIB-EX 2.5.1 (rtklibexplorer) dibungkus sebagai proses eksternal (`convbin`, `rnx2rtkp`), tidak ditulis ulang (ADR-002).
- LAS/LAZ: crate `las` dengan fitur `laz-parallel`, hanya dipakai di `lasio` (ADR-003).
- Numerik filter INS (aljabar linear): `nalgebra` (ADR-004 A). Desain filter: ADR-004 B, ditunda ke v0.1 langkah 4.
- GUI: egui/eframe, dengan syarat spike penampil point cloud lulus (ADR-005).
- Validasi: CloudStation dan GCP (ADR-006).
- CRS: UTM WGS84 zona otomatis, tinggi ellipsoid, Transverse Mercator sendiri (ADR-011).
- Distribusi: installer (Inno Setup) dan zip, masing-masing + `.sha256`, lewat workflow rilis sendiri (`dist/package.ps1`) di GitHub Actions, tanpa tanda tangan untuk v0.1 (ADR-008). Toolchain dikunci di `rust-toolchain.toml` (ADR-001).
- Build/CI: GitHub Actions (macOS, Linux, dan Windows wajib hijau). Workflow `ci` untuk fmt, clippy, test.

## 4. Struktur repo
Crate workspace rencana (nama paket `rustation-<crate>`):
```
time/        tipe waktu GPST, model jam perangkat → GPST, toleransi numerik terpusat
parse/       pembaca .sbg, .hesai, .ys, dan kalibrasi .profile/.camera
gnss/        pembungkus convbin/RTKLIB, UBX → RINEX, konfigurasi PPK
ins/         filter INS, smoother RTS, penulis SBET dan smrmsg
geo/         georeferensi, strip adjustment, transformasi CRS, GCP
lasio/       penulis LAS 1.4 / LAZ (PDRF 6 dan 7)
camera/      waktu foto, pose kamera, proyeksi, ortomosaik, oklusi
cli/         biner `rustation`
gui/         aplikasi desktop (setelah ADR-005)
validate/    pembanding terhadap CloudStation dan GCP, laporan
testdata/    helper jalur data uji (dev-dependency)
dist/        skrip paket rilis Windows (installer, zip), notice lisensi
docs/        adr/, plan/, research/, sessions/, user/
tests/       fixture kecil di git (cuplikan 10–30 detik per format)
data/        penerbangan sampel (terbuka dan hutan), di luar git; hanya MANIFEST.md yang masuk git
```
Setiap crate punya `SPEC.md` (tujuan, API publik, invariant, non-goals). Ubah kode publik = ubah SPEC.md di PR yang sama.

Pesan untuk pengguna: GUI Indonesia + Inggris, semua teks di `gui/src/text.rs`; CLI dan galat crate inti bahasa Inggris (ADR-013).

## 5. Reuse vs tulis sendiri
Wajib pakai library matang (jangan tulis ulang):
- PPK: RTKLIB (ADR-002).
- LAS/LAZ: library terpilih (ADR-003). Aljabar linear: library terpilih (ADR-004).
- Paralelisme, serialisasi, CLI, logging: crate standar komunitas. Tiap dependensi baru melewati aturan di bawah.

Memang harus ditulis sendiri (inti diferensiasi):
- Parser format vendor, model jam → GPST, filter INS dan smoother, georeferensi dan strip adjustment, pewarnaan dari foto, pembanding validasi.
- Desain filter INS diputuskan di ADR-004, bukan diasumsikan. Usulan: v0.1 loosely coupled (langkah pembaruan GNSS modular, SNR mask di PPK untuk data hutan), tightly coupled di v0.3 dengan kriteria terukur di penerbangan hutan.

Menambah dependensi baru: tulis ADR singkat (lisensi kompatibel, ukuran, aktivitas proyek, alternatif). Dependensi proprietary/berbayar dilarang.

## 6. Aturan numerik dan data
- Semua perhitungan geometri dan navigasi memakai `f64`. Satuan SI (meter, radian, detik) di dalam kode; derajat hanya di batas I/O.
- Sistem waktu: satu tipe waktu GPST di seluruh kode. Konversi dari jam sensor, UTC, dan EVENT_C hanya lewat satu modul, dengan test.
- Frame koordinat (body, IMU, LiDAR, kamera, ENU/NED, ECEF, CRS peta) didokumentasikan di `docs/` dan di tipe, bukan di komentar. Konvensi sudut dan tanda dicatat bersama contoh numerik.
- Dilarang membandingkan float dengan `==` atau epsilon ad hoc. Toleransi dipusatkan di satu modul dan didokumentasikan.
- Hasil harus deterministik, juga pada pemrosesan paralel (`rayon`): urutan reduksi ditetapkan.
- Jalur data tanpa `unwrap`, `expect`, atau panic. Galat bertipe dan menyebut file, offset, atau waktu yang bermasalah.
- File besar (7 GB per penerbangan) dibaca streaming atau per jendela; batas memori dicatat di benchmark.
- Parser wajib punya test properti dan fuzzing. Operasi numerik wajib punya test pada kasus tepi: celah GNSS, belokan, data kosong, lintang/bujur terbalik tanda.
- Keluaran LAS harus terbaca di CloudStation dan alat pihak ketiga yang dipakai tim (uji di CI bila memungkinkan).
- Kualitas dinilai dengan angka terhadap CloudStation dan GCP, bukan dengan melihat tampilan. Ambang `TODO` ditetapkan dari baseline pertama.
- Data uji ada di `data/`. `data/MANIFEST.md` memuat per penerbangan: medan, berkas, info base station, dan angka acuan CloudStation. Tes akurasi membandingkan dengan angka di manifest, bukan angka yang ditanam di kode.

## 7. PROTOKOL SKILL (WAJIB)
Skill `caveman` dan `ponytail` dipakai seperti di proyek lain milik pemilik. Versi dan mode terverifikasi untuk repo ini: `TODO` (verifikasi di sesi pertama). Agen lain memakai padanan aturan setara; jika tidak setara, catat di log sesi.

Awal setiap sesi (maks 10 baris):
1. Daftar skill/plugin aktif. Baca SKILL.md `caveman` dan `ponytail` (dan turunannya bila ada).
2. Ringkas 3 baris per skill: fungsi, mode, perintah. Jangan mengarang. Tidak ditemukan = katakan dan catat.
3. Pastikan mode yang diinginkan benar-benar aktif; jangan percaya perintah ganti mode tanpa verifikasi.

Pembagian:
| Skill | Berlaku | TIDAK berlaku |
|---|---|---|
| caveman (output ringkas) | status, log sesi, ringkasan antar-sesi, komentar review, laporan debug | SPEC.md, ADR, README, dokumen pengguna, laporan riset, pesan error untuk pengguna, kode dan identifier, peringatan keamanan/aksi destruktif/ambigu (pakai bahasa normal penuh) |
| ponytail (kode minimal, reuse dulu) | semua implementasi, refactor, review | mengurangi test, validasi input, error handling, penanganan waktu dan frame koordinat, toleransi numerik, aksesibilitas UI |

Tangga ponytail sebelum menulis kode: perlu ada? sudah ada di stdlib/dependensi/library terpilih? baru tulis versi paling kecil yang benar.
Mode usulan: ringan untuk kode numerik dan navigasi (`ins`, `geo`, `gnss`), standar untuk fitur umum, agresif untuk boilerplate, wrapper I/O, dan glue CLI/GUI.
Ukur dampak, jangan percaya klaim: catat baris kode (`tokei`), jumlah dependensi (`cargo tree`), waktu build CI, dan token per sesi.

## 8. Alur setiap tugas
1. Baca SPEC.md crate terkait dan test yang ada.
2. Rencana 5 baris (caveman). Tugas > 1 sesi: pecah dulu.
3. Tangga ponytail → implementasi minimal yang benar.
   3a. Cek apakah sudah ada di library terpilih (RTKLIB, LAS, numerik) sebelum menulis.
4. Tulis/ubah test dulu atau bersamaan. Jalankan test lokal.
5. `ponytail-review` (bila ada) untuk over-engineering.
6. Review silang agen lain khusus KEBENARAN (waktu, frame, tanda sudut, satuan, presisi), bukan hanya ukuran kode.
7. CI hijau.
8. Update SPEC.md/ADR bila perlu. Tulis log sesi (§11).

## 9. Perintah (isi setelah scaffold)
- Build: `cargo build --workspace`
- Test semua: `cargo test --workspace` (CI juga menjalankan `--release`)
- Test satu crate: `cargo test -p rustation-<crate>` (mis. `rustation-parse`)
- Lint/format: `cargo fmt --all --check` dan `cargo clippy --workspace --all-targets -- -D warnings`
- Gerbang lokal sebelum commit (sama dengan CI): fmt, clippy di atas, lalu `cargo test --workspace --locked` dan versi `--release`, dengan `RUSTATION_REQUIRE_DATA=1`. CI tidak punya `data/`; ia hanya menjalankan tes dari `tests/`.
- Pengecualian (keputusan pemilik 2026-12-23): bila perubahan hanya di `gui/` (dan dokumen), gerbang lokal cukup `cargo fmt --all --check`, `cargo clippy -p rustation-gui --all-targets -- -D warnings`, dan `cargo test -p rustation-gui --locked`; CI Windows dan Ubuntu tetap wajib hijau sebelum merge. Gerbang penuh tetap wajib bila crate lain, `Cargo.toml`, atau `Cargo.lock` ikut berubah, dan sebelum rilis.
- CLI: `cargo run -p rustation-cli -- info <file>`
- Test dengan data sampel: `RUSTATION_DATA` menunjuk folder `data/` (set di `.claude/settings.local.json`, tidak di-commit). Tes memakai `testdata::data_file("sample2/<berkas>")` (nama folder dan jenis medan di `data/MANIFEST.md`); bila data tidak ada, tes dilewati, kecuali `RUSTATION_REQUIRE_DATA=1` yang menjadikannya gagal. Perintah (PowerShell): `$env:RUSTATION_REQUIRE_DATA = "1"; cargo test --workspace --locked`
- Cuplikan fixture untuk CI: `rustation extract --from <t0> --to <t1>` (`TODO`: perintah belum ada).
- Benchmark: `TODO`
- Validasi terhadap CloudStation/GCP: `TODO` (perintah di crate `validate`)

## 10. Definisi selesai (semua wajib)
- [ ] Test unit + property-based untuk perilaku baru lulus
- [ ] CI hijau
- [ ] Tidak ada regresi benchmark atau akurasi > `TODO`%
- [ ] Hasil terhadap CloudStation/GCP dicatat bila perubahan menyentuh trajektori, georeferensi, atau warna
- [ ] SPEC.md/ADR diperbarui, bahasa normal
- [ ] Checklist skill di bawah lulus
- [ ] Manusia dapat menjelaskan perubahan dari ringkasan PR (jika tidak, sederhanakan)

Checklist skill akhir tugas: skill dibaca/aktif? tangga ponytail dijalankan dan dicatat? test tidak berkurang? dokumen manusia ditulis bahasa normal? Laporkan lulus/gagal.

## 11. Log sesi
Tulis di `docs/sessions/YYYY-MM-DD-<topik>.md` (gaya caveman, maks 15 baris): tujuan, yang selesai, keputusan, yang gagal, langkah berikut. Dipakai sebagai konteks sesi berikutnya, jangan mengandalkan memori percakapan.

## 12. Peran agen
Usulan awal; pemilik boleh mengubahnya.
- Claude Code: perancangan, implementasi crate inti (`ins`, `gnss`, `geo`), refactor besar, ADR, SPEC.
- Gemini: implementasi `parse`, `lasio`, `validate`, `cli`, test tambahan, benchmark, dokumentasi, review silang pekerjaan Claude.
- Aturan: agen yang menulis kode tidak jadi satu-satunya reviewer kodenya. Tukar peran per PR.
- Laporan "hijau" dari agen mana pun tidak cukup: baca diff dan jalankan gerbang sendiri.
- Subagen tidak menulis ke git; commit dan PR dilakukan oleh agen utama atas arahan pemilik.

## 13. Git
- Branch: `feat/<crate>-<topik>`, `fix/...`, `refactor/...`, `docs/...`, `spike/...` (spike tidak di-merge ke main; hanya hasil tulisannya).
- Commit kecil, Conventional Commits (`feat(parse): ...`).
- Main selalu hijau. Tidak ada push langsung ke main.
- PR: ringkasan 3–5 baris, risiko, test yang ditambah, hasil benchmark atau perbandingan CloudStation/GCP bila relevan.
- Perubahan yang terlihat pengguna dicatat di `CHANGELOG.md` bagian versi berikut.
- Rilis: versi di `[workspace.package]` `Cargo.toml`. Mekanisme: tag `vX.Y.Z` memicu `.github/workflows/release.yml` yang membangun installer dan zip + `.sha256` dan membuat draft release (ADR-008). Pemilik yang mempublikasikan.

## 14. Checkpoint manusia
Wajib persetujuan manusia sebelum: menambah dependensi, mengubah pengaturan RTKLIB yang tervalidasi, mengubah sistem waktu atau konvensi frame/sudut, mengubah desain filter INS, mengubah format keluaran (SBET, LAS), mengubah API publik, mengubah toleransi numerik, menghapus test, perubahan lisensi, membuat atau mendorong tag rilis, atau menghapus branch. Review manusia rutin: tiap akhir fase + tiap 2 minggu baca ulang SPEC.md crate inti.

## 15. Dilarang
- Menyalin kode/SDK/aset/biner milik vendor, CloudStation, atau software proprietary lain.
- Dependensi proprietary/berbayar.
- Menghapus atau melemahkan test agar CI hijau.
- Mengarang fakta (isi format sensor, API library, angka akurasi, hasil benchmark). Tanpa sumber = tandai "asumsi".
- Memasukkan data penerbangan mentah, GCP, atau data klien ke git, atau membaca berkas di `data/` ke konteks (pakai `data/MANIFEST.md`, `rustation info`, atau keluaran tes).
- Aksi destruktif (hapus file/branch, force push, ubah CI secret) tanpa konfirmasi manusia.

## 16. Anggaran konteks dan token
- Satu sesi = satu tugas kecil dengan konteks terfokus (crate + SPEC + test terkait). Jangan muat data penerbangan besar atau seluruh repo.
- Simpan hasil riset ke `docs/research/` supaya tidak diulang.
- Akhir sesi: log sesi + ringkasan 5 baris untuk sesi berikutnya.