# 2026-12-24: "Jalankan" pewarnaan untuk seluruh proyek

- Tujuan (pemilik): pewarnaan pada proyek dengan banyak penerbangan cukup sekali klik.
- Selesai: `App::colour_plan` (daftar di dialog dan antrean dari satu fungsi), hanya penerbangan yang perlu yang diproses, yang bermasalah disebut dan ditinggalkan.
- Keputusan: kelompok strip adjustment berjalan utuh atau ditinggalkan utuh, juga bila masalahnya di folder (`Project::joint_all`). "Proses" tidak berubah.
- Review silang: Opus low (kuota Gemini habis), 4 temuan, semua diperbaiki: kelompok dengan folder bermasalah, hasil yang masih sesuai dilaporkan gagal, masalah palsu saat trajektori dimuat, pembacaan folder di thread UI.
- Susulan (pemilik): satu ortomosaik untuk semua penerbangan proyek sudah jalan lewat rencana yang sama; ditambah tes, teks, dan panduan. Batas 4 GiB per berkas tetap (baca per jendela: v0.2).
- Gerbang GUI: 206 + 31 lulus.
- Skill: ponytail lite, caveman. Belum dicek: jendela asli dan proses berwarna sungguhan untuk beberapa penerbangan.
- Berikut: penyamaan warna antar hari tetap di v0.2.
