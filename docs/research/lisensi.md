# Riset lisensi proyek (ADR-007)

Tanggal riset: 2026-12-20. Ini bukan nasihat hukum. Pemilik yang memutuskan.

## Ringkasan

- RTKLIB yang akan dibungkus berlisensi **BSD 2-clause** (fork demo5, berkas `license.txt`); itu permisif dan tidak memaksakan lisensi tertentu pada RUSTATION. Syaratnya hanya mencantumkan notice di dokumentasi yang menyertai biner. Versi RTKLIB sampai 2.4.1 berlisensi GPLv3; jangan pakai versi itu bila ingin lisensi permisif.
- Repo hulu RTKLIB menyebut "BSD 2-clause plus two additional exclusive clauses" yang tidak sempat saya baca; perlu dibaca sebelum memilih sumber RTKLIB.
- Mayoritas crate Rust memakai MIT atau Apache-2.0. Pedoman API Rust menyarankan `MIT OR Apache-2.0` untuk kompatibilitas maksimum ekosistem.
- Semua opsi permisif (MIT, Apache-2.0, dual) kompatibel dengan membundel RTKLIB. Opsi copyleft (MPL, GPL) juga bisa, dengan konsekuensi berbeda untuk pengguna dan kontributor.
- Alat: `cargo-deny` (cek lisensi di CI) dan `cargo-about` (membuat berkas notice pihak ketiga).

## Temuan (dengan sumber)

### RTKLIB
- Fork demo5: BSD 2-clause, hak cipta 2007-2020 T. Takasu; produk komersial atau non-komersial yang memakai, menaut, atau menyertakan RTKLIB diizinkan bila syarat dipenuhi; biner wajib menyertakan hak cipta, daftar syarat, dan disclaimer di dokumentasi; biner pendamping Windows tunduk lisensi aslinya; sampai 2.4.1 GPLv3 [1].
- Hulu: BSD 2-clause plus dua klausul tambahan yang tidak diuraikan di halaman yang dibaca; hak cipta 2007-2013; sampai 2.4.1 GPLv3 [2].

### Sifat tiap lisensi (ringkasan choosealicense.com)

| Lisensi | Syarat utama | Paten | Catatan | Sumber |
|---|---|---|---|---|
| MIT | Pertahankan lisensi dan hak cipta; boleh dijadikan karya lebih besar dengan syarat lain, tanpa sumber | Halaman tidak menyebut hibah paten | Paling pendek | [3] |
| Apache-2.0 | Sertakan salinan lisensi; pertahankan notice; tandai berkas yang diubah; teruskan isi NOTICE bila ada | Kontributor memberi lisensi paten bebas royalti atas kontribusinya; berakhir bagi pihak yang menggugat paten atas karya itu | Kompatibel dengan GPLv3, tidak dengan GPLv2 [4][5] | [4][5] |
| MIT OR Apache-2.0 | Penerima memilih salah satu | Penerima dapat memilih Apache-2.0 untuk mendapat hibah paten | Standar yang dianjurkan pedoman API Rust untuk crate pustaka [6] | [6] |
| MPL-2.0 | Copyleft tingkat berkas: berkas yang dicakup dan modifikasinya tetap tersedia dengan MPL; boleh digabung dalam karya lebih besar berlisensi lain | Hibah paten kontributor; berakhir bila menggugat | Kompatibel dengan GPL/LGPL/AGPL lewat Section 3.3 kecuali ditandai "Incompatible With Secondary Licenses" [5] | [7][5] |
| GPL-3.0 | Sumber lengkap saat menyebarkan biner (bisa lewat penawaran tertulis 3 tahun); seluruh karya turunan harus GPL | Hibah paten kontributor; tidak boleh menggugat paten atas program | Kompatibel dengan Apache-2.0 sebagai dependensi [5]; tidak dengan GPLv2 saja | [8][5] |
| LGPL | Tidak saya buka. Asumsi: copyleft pada pustaka itu sendiri, dengan syarat tautan; penautan statis crate Rust menimbulkan pertanyaan yang perlu ditelaah | | Bukan kebiasaan ekosistem Rust (asumsi) | |

### Implikasi untuk RUSTATION
- Dependensi crate bertipe MIT/Apache-2.0 dapat dipakai di proyek dengan lisensi apa pun dari tabel di atas; yang berlisensi GPLv2-only tidak bisa digabung dengan Apache-2.0 [5].
- Bila proyek dilisensikan GPL-3.0: kode proprietary pihak ketiga tidak bisa ditautkan; seluruh biner tersebar harus menyertakan atau menawarkan sumber [8]. Ini tidak masalah bagi penguji, tetapi menghalangi relisensi komersial tertutup di masa depan.
- Bila MPL-2.0: modifikasi berkas milik RUSTATION wajib tetap MPL, tetapi dapat digabung dengan karya lain [7].
- Bila permisif: siapa pun, termasuk vendor, boleh memakai dan menutup kode turunan. Sesuai dengan klausa clean-room AGENTS.md hanya bila tidak ada kode vendor yang tercampur.
- Pilihan GUI berinteraksi dengan lisensi: Slint dapat dipakai di bawah GPLv3 (proyek ikut GPL) atau Royalty-Free (bukan sumber terbuka; wajib atribusi) [9][10]. egui, iced, AccessKit, dist, cargo-about, cargo-wix berlisensi MIT atau Apache-2.0 (lihat `gui.md`, `distribusi-windows.md`).
- Tanda tangan kode gratis SignPath Foundation menuntut semua komponen berlisensi OSI tanpa dual-licensing komersial dan tanpa kode proprietary [11].
- Lisensi proyek ini memengaruhi kebijakan AGENTS.md §14: perubahan lisensi memerlukan persetujuan manusia.

### Alat

| Alat | Fungsi | Sumber |
|---|---|---|
| cargo-deny 0.22.3 (2026-12-03) | Bagian `[licenses]` pada `deny.toml`: `allow` (daftar SPDX; selain itu ditolak), `exceptions` per crate, `confidence-threshold` (bawaan 0,8), `clarify` untuk crate tanpa metadata lisensi; lisensi GNU dicocokkan ketat per varian sejak 0.18.4 | [12][13] |
| cargo-about | Membuat daftar lisensi seluruh dependensi: `cargo about init` membuat `about.toml` dan `about.hbs`; `cargo about generate about.hbs > license.html`; MSRV 1.81.0; dwilisensi Apache-2.0 atau MIT; README menyatakan keluarannya bukan nasihat hukum | [14] |

### Isi berkas notice pihak ketiga (usulan)
Berdasarkan syarat yang dibaca di atas: untuk setiap komponen yang disebarkan dalam biner atau arsip, sebutkan nama, versi, pemegang hak cipta, ID SPDX, dan teks lisensi penuh. Wajib atau patut ada:
1. RTKLIB (BSD 2-clause): hak cipta, daftar syarat, disclaimer [1].
2. Apache-2.0: salinan lisensi dan isi NOTICE bila ada [4].
3. MIT/BSD lain: teks hak cipta dan lisensi [3].
4. Crate Rust transitif: dihasilkan `cargo about` dari `Cargo.lock`.
5. Aset non-kode (font, ikon): lisensinya masing-masing (asumsi; belum ada daftar).
6. Berkas diletakkan di akar arsip rilis (lewat opsi `include` dist) dan dapat dibuka dari layar About aplikasi.

## Opsi (ditampilkan netral)

| Opsi | Cocok bila | Biaya/risiko |
|---|---|---|
| A. MIT | Ingin sesederhana mungkin, penggunaan seluas-luasnya | Tanpa hibah paten eksplisit; turunan boleh ditutup |
| B. Apache-2.0 | Ingin hibah paten eksplisit dan syarat notice jelas | Tidak kompatibel dengan GPLv2-only; sedikit lebih administratif |
| C. MIT OR Apache-2.0 | Ingin mengikuti kebiasaan ekosistem Rust dan kompatibilitas maksimum | Dua berkas lisensi; kontribusi masuk di bawah keduanya |
| D. MPL-2.0 | Ingin perbaikan pada berkas inti kembali ke komunitas tanpa memaksa seluruh aplikasi terbuka | Kurang umum di ekosistem Rust (asumsi); perlu header per berkas |
| E. GPL-3.0 | Ingin semua turunan tetap terbuka; atau memakai Slint secara gratis | Membatasi integrasi proprietary; relisensi tertutup tidak mungkin tanpa persetujuan semua kontributor |
| F. LGPL | Tidak ditelaah mendalam | Tidak direkomendasikan tanpa riset lanjutan |

## Pilihan pemilik

Tidak ada rekomendasi tunggal. Catatan: opsi C adalah bawaan yang dianjurkan pedoman API Rust untuk crate [6]. Untuk aplikasi (bukan pustaka), A atau C sama-sama wajar. Pemilik memutuskan di ADR-007; isi `AGENTS.md` §1 (`Lisensi: TODO`) diperbarui setelah itu.

## Pertanyaan terbuka

1. Apakah pemilik ingin memungkinkan penggunaan komersial tertutup oleh pihak lain atas kode RUSTATION? (menentukan permisif vs copyleft)
2. Siapa pemegang hak cipta (pemilik pribadi atau badan)? Perlu untuk baris `Copyright` dan untuk kemungkinan penandatanganan kode.
3. Apakah kontributor luar akan diterima? Bila ya, perlu kebijakan kontribusi (DCO atau CLA).
4. Teks "dua klausul tambahan" lisensi RTKLIB hulu belum dibaca; sumber RTKLIB (hulu atau demo5) belum diputuskan (ADR-002).
5. Apakah ada data atau aset vendor (profil kalibrasi, contoh data) yang akan dikirim bersama aplikasi? Itu butuh telaah lisensi sendiri dan tunduk pada larangan clean-room.
6. Apakah proyek akan menyertakan font/ikon pihak ketiga di GUI?
7. Detail LGPL dan hibah paten MIT tidak diverifikasi di luar ringkasan choosealicense.

## Sumber

1. https://raw.githubusercontent.com/rtklibexplorer/RTKLIB/demo5/license.txt
2. https://raw.githubusercontent.com/tomojitakasu/RTKLIB/master/readme.txt
3. https://choosealicense.com/licenses/mit/
4. https://choosealicense.com/licenses/apache-2.0/
5. https://www.gnu.org/licenses/license-list.html (hanya 100.000 karakter pertama dibaca)
6. https://rust-lang.github.io/api-guidelines/necessities.html
7. https://choosealicense.com/licenses/mpl-2.0/
8. https://choosealicense.com/licenses/gpl-3.0/
9. https://github.com/slint-ui/slint
10. https://slint.dev/legal/royalty-free/
11. https://signpath.org/terms
12. https://api.github.com/repos/EmbarkStudios/cargo-deny/releases/latest
13. https://embarkstudios.github.io/cargo-deny/checks/licenses/cfg.html
14. https://github.com/EmbarkStudios/cargo-about
