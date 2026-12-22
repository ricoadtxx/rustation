# 2026-12-22 paket Windows (7e)

- Tujuan: zip rilis Windows + panduan pengguna.
- Selesai: `dist/` (package, get-rtklib, smoke, about, LICENSE-RTKLIB), `release.yml`, `docs/user/` ID+EN, README/ROADMAP/CHANGELOG.
- Keputusan: `dist` (cargo-dist) dibuang, tak bisa satukan biner dua paket (ADR-008 revisi). CRT statis. Notice lewat cargo-about 0.9.3.
- Ponytail lite, caveman: jalan.
- Temuan review diperbaiki: clarify libm/dpi, hash exe RTKLIB, smoke RTKLIB, README keluar zip, BOM GCP, panduan (bias 0,2 m, pusat antena, geoid N, gcp_used).
- Belum: workflow jalan di GitHub, uji PC bersih tanpa VC++/Smart App Control, review silang.
