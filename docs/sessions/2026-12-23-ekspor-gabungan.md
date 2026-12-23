# 2026-12-23: ekspor gabungan

- Tujuan: beberapa penerbangan selesai diekspor sebagai satu LAS/LAZ.
- Selesai: `lasio::merge`, `rustation merge`, dan "Gabungkan jadi satu berkas" di dialog Ekspor.
- Keputusan: beda tinggi antar penerbangan tidak dikoreksi (SBET dan strip adjustment tetap per penerbangan). Nomor jalur masukan berikutnya digeser supaya tidak bentrok.
- Ditolak: berwarna dicampur tanpa warna, zona UTM lain, skala atau extra bytes berbeda.
- Terukur (sintetis, 2 x 3 juta titik): kecepatan setara `convert`, sekitar 2,5 juta titik/s ke LAZ.
- Belum: gerbang penuh dengan `data/`, gabungan penerbangan nyata, dibuka di Global Mapper, tampilan dialog di jendela asli.
