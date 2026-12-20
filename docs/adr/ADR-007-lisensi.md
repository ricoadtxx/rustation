# ADR-007 — Lisensi proyek

- Status: diterima (2026-12-20): GPL-3.0
- Tanggal: 2026-12-20
- Pengambil keputusan: pemilik

## Konteks

README menyebut RUSTATION sebagai perangkat lunak sumber terbuka, tetapi lisensinya belum dipilih. Lisensi harus ditetapkan sebelum rilis publik. Riset: [lisensi.md](../research/lisensi.md).

Fakta yang memengaruhi pilihan:
- RTKLIB-EX berlisensi BSD 2-clause dan dibundel sebagai proses eksternal (ADR-002). Lisensi ini cocok dengan semua opsi di bawah, asalkan notice-nya disertakan.
- Dependensi yang diusulkan: `las` (MIT), `laz` (Apache-2.0), `nalgebra` (Apache-2.0), egui/eframe (MIT OR Apache-2.0). Semuanya cocok dengan semua opsi di bawah. Apache-2.0 tidak cocok dengan GPLv2-only, tetapi tidak ada opsi GPLv2 di sini.
- Penandatanganan kode gratis lewat SignPath Foundation mensyaratkan lisensi OSI tanpa dual-licensing komersial (ADR-008).
- Slint (cadangan GUI) hanya gratis dengan GPLv3 atau lisensi royalty-free yang bukan sumber terbuka (ADR-005).

## Opsi (netral)

| Opsi | Cocok bila | Biaya/risiko |
|---|---|---|
| A. MIT | Ingin paling sederhana dan penggunaan seluas-luasnya | Tanpa hibah paten eksplisit; turunan boleh tertutup |
| B. Apache-2.0 | Ingin hibah paten eksplisit dan aturan notice yang jelas | Sedikit lebih administratif |
| C. MIT OR Apache-2.0 | Ingin mengikuti kebiasaan ekosistem Rust | Dua berkas lisensi |
| D. MPL-2.0 | Ingin perbaikan pada berkas inti kembali ke komunitas tanpa memaksa seluruh aplikasi terbuka | Kurang umum di Rust; header per berkas |
| E. GPL-3.0 | Ingin semua turunan tetap terbuka; membuka opsi Slint gratis | Menutup kemungkinan integrasi tertutup; relisensi butuh persetujuan semua kontributor |

## Keputusan

Pemilik memilih **opsi E: GPL-3.0** (SPDX `GPL-3.0-only`). Teks lisensi ada di berkas `LICENSE` di root repo, diambil dari GitHub licenses API (`licenses/gpl-3.0`).

Konsekuensi pilihan ini:
- Semua turunan RUSTATION yang didistribusikan harus tetap terbuka dengan GPL-3.0.
- Dependensi permisif (MIT, Apache-2.0, BSD-2) tetap boleh dipakai. Apache-2.0 cocok dengan GPL-3.0.
- Slint (cadangan GUI, ADR-005) menjadi bisa dipakai gratis lewat cabang GPL-3.0-nya.
- GPL-3.0 adalah lisensi OSI, jadi syarat lisensi SignPath Foundation (ADR-008) tetap terpenuhi.
- Relisensi di kemudian hari butuh persetujuan semua kontributor.

Perubahan yang dibuat atau masih harus dibuat:
- selesai: berkas `LICENSE` di root; AGENTS.md §1, README, dan CONTRIBUTING diperbarui;
- saat scaffold: `license = "GPL-3.0-only"` di `[workspace.package]`, dan `cargo-deny` di CI dengan daftar lisensi yang diizinkan;
- saat rilis: berkas notice pihak ketiga (dibangkitkan `cargo-about`) ditambah notice RTKLIB di arsip rilis.

## Pertanyaan untuk pemilik

- Siapa pemegang hak cipta: pribadi atau badan? Ini menentukan baris `Copyright` dan kelayakan penandatanganan kode.
- Apakah kontribusi luar akan diterima? Kalau ya, apakah perlu DCO?
