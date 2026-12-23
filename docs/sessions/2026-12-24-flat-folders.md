# 2026-12-24: folder sbet dan strip_adjustment tanpa subfolder

- Tujuan (pemilik): berkas SBET langsung di `<proyek>/sbet`, laporan strip langsung di `<proyek>/strip_adjustment`; peringatan untuk nama yang membingungkan.
- Selesai: stem bebas per proses (`_2`, `_3`), publikasi SBET dengan `.sbet` terakhir dan dibatalkan bila gagal, baris `strip_report:`, peringatan nama folder sama dan nama proyek sama dengan nama penerbangan.
- Bug lama diperbaiki: pada proses bersama, dua anggota bisa memilih folder hasil yang sama, lalu yang kedua gagal.
- Keputusan: awan titik tetap di `output/<nama>/`; berkas proyek lama tidak dipindah; laporan gabungan memakai `_combined` bila namanya bentrok.
- Review silang: fallback Opus low (kuota Gemini habis). 7 temuan, 6 diperbaiki.
- Tidak dikerjakan: peringatan bila nama penerbangan berakhiran `_2` mirip hasil proses ulang penerbangan lain; tidak ada yang tertimpa.
- Skill: ponytail lite, caveman. Belum dicek: jendela asli, CLI asli dengan susunan baru (tes memakai pipeline tiruan), pindah antar drive sungguhan.
