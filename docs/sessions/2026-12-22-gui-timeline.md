# Sesi 2026-12-22: timeline jalur (7c bagian 2)

- Tujuan: segmentasi jalur, belokan, dan transit dengan timeline per jalur di bawah penampil.
- Selesai: `viewer/timeline.rs`; segmen dihitung dari `point_source_id` dan waktu titik yang dimuat; klik atau keyboard menampilkan satu segmen saja.
- Keputusan: tidak ada berkas baru dari pipeline; indeks segmen 8 bit di vertex; di atas 255 segmen atau tanpa waktu GPS, timeline tidak muncul.
- Review silang (Opus low, Gemini 0%): 5 temuan; 4 diperbaiki, 1 dicatat sebagai batas di SPEC (blok survei kedua terhitung transit atau belokan).
- Uji jendela asli: tangkapan layar 14 dan 20 jalur sintetis, 1400x850 dan 900x700, Indonesia + Inggris.
- Belum: penerbangan asli, pembaca layar, 5 juta titik ke atas.
- Berikut: pewarnaan (6b, 6c, 7d).
