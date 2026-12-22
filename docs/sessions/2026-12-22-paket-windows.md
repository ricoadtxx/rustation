# 2026-12-22 paket Windows (7e)

- Tujuan: zip rilis Windows + panduan pengguna.
- Selesai: `dist/` (package, get-rtklib, smoke, about, LICENSE-RTKLIB), `release.yml`, `docs/user/` ID+EN, README/ROADMAP/CHANGELOG.
- Keputusan: `dist` (cargo-dist) dibuang, tak bisa satukan biner dua paket (ADR-008 revisi). CRT statis. Notice lewat cargo-about 0.9.3.
- Ponytail lite, caveman: jalan.
- Panduan memuat pewarnaan dari branch gui-color/ortho-color: merge itu dulu sebelum tag.
- Belum: workflow jalan di GitHub, uji PC bersih tanpa VC++/Smart App Control, review silang.
