# SPEC: rustation-geo

## Tujuan
Mengubah titik sensor menjadi koordinat peta memakai trajektori dan kalibrasi, menyesuaikan antar-strip, dan mengikat ke GCP.

## API publik
Belum ada. API pertama ditambahkan bersama SPEC ini dalam PR yang sama (AGENTS.md §4).

## Invariant
- Rumus georeferensi dan konvensi sudut didokumentasikan di `docs/` dengan contoh numerik.
- Toleransi numerik terpusat di satu modul.
- Urutan reduksi paralel ditetapkan sehingga hasil deterministik.

## Non-goals
- Klasifikasi ground (v0.4+).
- Transformasi CRS sebelum ADR CRS diterima.

## Rujukan
AGENTS.md §4, §6; ADR-006
