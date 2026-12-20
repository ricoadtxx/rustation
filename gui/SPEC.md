# SPEC: rustation-gui

## Tujuan
Lapisan tampilan di atas crate inti: beranda proyek, impor penerbangan, timeline jalur, wizard, pengaturan, overlay progres, dan penampil point cloud 3D.

## API publik
Belum ada. API pertama ditambahkan bersama SPEC ini dalam PR yang sama (AGENTS.md §4).

## Invariant
- Logika aplikasi tidak bergantung pada egui; `gui` hanya memanggil crate inti, seperti `cli`.
- Pekerjaan panjang berjalan di thread kerja; UI tidak pernah terkunci oleh pekerjaan itu.
- Pembaca layar (NVDA/Narrator) diuji sebelum v0.1.

## Non-goals
- Implementasi sebelum spike penampil lulus (ADR-005).

## Rujukan
ADR-005; `docs/research/gui.md`
