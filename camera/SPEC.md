# SPEC: rustation-camera

## Tujuan
Menentukan waktu foto (EVENT_C → GPST + latensi), pose kamera per foto, proyeksi titik ke foto, dan warna RGB per titik, termasuk opsi ortomosaik GeoTIFF.

## API publik
Belum ada. API pertama ditambahkan bersama SPEC ini dalam PR yang sama (AGENTS.md §4).

## Invariant
- Latensi foto dan pasangan foto↔EVENT_C diukur pada lebih dari satu penerbangan sebelum dijadikan default.
- Kalibrasi kamera bisa ditimpa pengaturan pengguna dan tercatat di laporan.

## Non-goals
- Oklusi, blending, dan koreksi warna (v0.2).

## Rujukan
ROADMAP.md v0.1 langkah 6; `docs/research/prototipe-pelajaran.md`
