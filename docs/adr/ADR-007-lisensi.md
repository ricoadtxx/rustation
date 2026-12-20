# ADR-007 — Lisensi proyek

- Status: usulan (menunggu pilihan pemilik)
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

Dipilih pemilik. Setelah dipilih, perubahan berikut dibuat dalam satu PR:
- berkas `LICENSE` (atau `LICENSE-MIT` dan `LICENSE-APACHE`) di root;
- `license` di `[workspace.package]`;
- AGENTS.md §1, README, dan CONTRIBUTING diperbarui;
- `cargo-deny` di CI untuk memeriksa lisensi dependensi;
- berkas notice pihak ketiga (dibangkitkan `cargo-about`) ditambah notice RTKLIB di arsip rilis.

## Pertanyaan untuk pemilik

- Opsi A–E mana yang dipilih?
- Siapa pemegang hak cipta: pribadi atau badan? Ini menentukan baris `Copyright` dan kelayakan penandatanganan kode.
- Apakah kontribusi luar akan diterima? Kalau ya, apakah perlu DCO?
