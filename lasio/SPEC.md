# SPEC: rustation-lasio

## Tujuan
Menulis point cloud ke LAS 1.4 PDRF 6 (tanpa warna) dan PDRF 7 (RGB 16 bit) atau LAZ, secara streaming.

## API publik
Belum ada. API pertama ditambahkan bersama SPEC ini dalam PR yang sama (AGENTS.md §4).

## Invariant
- Memakai crate `las` dengan fitur `laz-parallel` (ADR-003); crate lain tidak melihat tipe `las`.
- Keluaran LAZ sama byte-per-byte antara 1 thread dan N thread.
- Berkas terbaca di CloudStation dan alat pihak ketiga tim.

## Non-goals
- Membaca LAS untuk pemrosesan.
- Format titik selain 6 dan 7.
- COPC.

## Rujukan
ADR-003; `docs/research/las-laz.md`
