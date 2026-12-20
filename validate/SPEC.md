# SPEC: rustation-validate

## Tujuan
Menghitung metrik trajektori, point cloud, antar-strip, dan GCP, lalu menulis laporan JSON dan Markdown per penerbangan.

## API publik
Belum ada. API pertama ditambahkan bersama SPEC ini dalam PR yang sama (AGENTS.md §4).

## Invariant
- Angka acuan dibaca dari `data/MANIFEST.md`, tidak ditanam di kode.
- Ambang lulus/gagal ditetapkan pemilik setelah baseline (AGENTS.md §14).

## Non-goals
- Visualisasi interaktif.

## Rujukan
ADR-006; `docs/research/validasi.md`
