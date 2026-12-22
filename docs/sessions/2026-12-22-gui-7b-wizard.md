# Sesi 2026-12-22: 7b wizard dan pengaturan

- Tujuan: wizard trajektori, kalibrasi, GCP, strip adjustment di aplikasi; tutup temuan review 7a.
- Selesai: `options.rs` (isian, cek, argumen CLI), `view/`, `probe.rs` (cek berkas di thread lain), proyek versi 2, folder hasil per proses, bunuh pohon proses, cek jarak base di `ppk`/`sbet`.
- Review silang: subagen Opus low (kuota Gemini 0%). 7a: 8 temuan, 7b: 9 temuan; semua ditutup.
- Saya temukan sendiri: batal tepat saat `sbet` selesai diabaikan; diperbaiki, ada tes.
- Keputusan: `BSL-1.0` masuk `deny.toml` (clipboard Windows, ADR-005), di bawah mandat otonom. Nilai LiDAR ketik wajib enam angka. Nilai kamera belum dipakai sampai 7d (`CAMERA_WIRED`).
- Desain visual terpisah: `docs/design/gui.md`; tema belum dipasang.
- Belum diuji: data asli lewat aplikasi, NVDA/Narrator, jalur Unix untuk bunuh proses.
- Batas: buka proyek dan simpan masih di thread UI; jalur jaringan mati bisa membekukan jendela.
- Berikut: 7c dipasang ke aplikasi dengan tema, lalu 7d setelah 6b dan 6c.
