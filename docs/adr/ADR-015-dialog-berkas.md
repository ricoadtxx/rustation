# ADR-015 — Dialog pilih berkas dan folder

- Status: diterima 2026-12-22, mandat otonom pemilik
- Tanggal: 2026-12-22
- Pengambil keputusan: pemilik (mandat otonom)

## Konteks

Pemilik meminta aplikasi desktop setara prototipe, yang punya tombol pilih berkas dan folder di setiap kolom jalur (v0.1 langkah 8a). egui tidak menyediakan dialog berkas. AGENTS.md §5: dependensi baru butuh ADR singkat.

## Keputusan

`rfd` 0.18 dengan `default-features = false` dan fitur `xdg-portal` (hanya berpengaruh di Linux), dipakai hanya di biner `gui`. Di Windows dan macOS ia memanggil dialog bawaan sistem operasi.

| | |
|---|---|
| Versi terkunci | `rfd` 0.18.0 |
| Lisensi | MIT, diizinkan `deny.toml` |
| Dependensi langsung di Windows (`cargo tree`) | `log`, `raw-window-handle`, `windows-sys`: semuanya sudah dipakai lewat `eframe` |
| Crate baru di `Cargo.lock` | satu: `rfd`; di macOS juga versi kedua `objc2-uniform-type-identifiers` (0.3.2 di samping 0.2.2) |

Dialog dipanggil di thread UI (syarat macOS) dan dikunci pada jendela aplikasi. Selama dialog terbuka jendela tidak digambar ulang; dialog tidak bisa dibuka selama pemrosesan berjalan. Kolom teks tetap ada, jadi jalur masih bisa ditempel atau diketik.

## Alternatif yang ditolak

- Memanggil API dialog Windows sendiri: butuh kode `unsafe` COM dan hanya untuk satu platform.
- Dialog buatan sendiri di egui (`egui-file-dialog`): tampilannya bukan dialog Windows yang dikenal pengguna, tanpa pintasan folder dan drive jaringan bawaan.
