# Panduan pengguna RUSTATION

Versi bahasa Inggris: [guide.md](guide.md).

## 1. Apa yang dikerjakan RUSTATION

RUSTATION mengubah berkas mentah penerbangan LiDAR UAV YellowScan menjadi point cloud (LAS atau LAZ): menghitung trajektori, melakukan georeferensi titik, bila diminta menyesuaikan jalur terbang satu sama lain dan terhadap titik kontrol (GCP), dan bila diminta mewarnai titik dari foto udara atau ortomosaik.

Perangkat yang didukung: YellowScan Qube 640 dengan pemindai Hesai XT32M2X. Sensor lain belum didukung.

Aplikasi ini belum menjamin akurasi. Periksa setiap hasil terhadap titik kontrol Anda sendiri.

## 2. Yang dibutuhkan

- Windows 10 atau 11, 64-bit (x86_64).
- Kartu grafis yang mendukung DirectX 12 atau Vulkan, untuk tampilan 3D.
- Ruang disk kosong untuk berkas penerbangan dan hasil. Satu penerbangan mentah bisa beberapa gigabyte.
- Memori: pewarnaan dari foto butuh sekitar 2 GB.
- Untuk pekerjaan survei: data observasi GNSS base station (RINEX) dan koordinat base station.

## 3. Unduh, periksa, pasang

1. Dari https://github.com/ricoadtxx/rustation/releases unduh installer `rustation-<versi>-setup.exe` dan berkas bernama sama berakhiran `.exe.sha256`.
2. Buka PowerShell di folder unduhan, jalankan dengan nama berkas yang sebenarnya:
   ```powershell
   Get-FileHash .\rustation-<versi>-setup.exe -Algorithm SHA256
   Get-Content .\rustation-<versi>-setup.exe.sha256
   ```
   Kedua kode panjang itu harus sama (huruf besar atau kecil tidak masalah). Bila berbeda, hapus installer dan jangan dipakai.
3. Klik dua kali installer dan ikuti langkahnya. Program dipasang hanya untuk akun Windows Anda dan tidak butuh hak admin. RTKLIB sudah termasuk.
4. Jalankan **RUSTATION** dari Start Menu.

Untuk memperbarui, jalankan installer yang lebih baru di atas versi lama. Untuk menghapus program, pakai **Settings** > **Apps** di Windows. Proyek, hasil, dan pengaturan program tetap ada pada kedua kasus.

Ada juga versi tanpa pemasangan, `rustation-<versi>-x86_64-pc-windows-msvc.zip`: periksa dengan cara yang sama, pilih **Extract All** (Ekstrak Semua), lalu jalankan `rustation-gui.exe`. Biarkan semua berkas tetap bersama: ia membutuhkan `rustation.exe` dan folder `rtklib` di sampingnya.

Program ini tidak bertanda tangan digital. Windows SmartScreen bisa menampilkan "Windows protected your PC": pilih **More info**, lalu **Run anyway**, hanya setelah kedua kode sama. Di Windows 11, **Smart App Control** bisa memblokir program sama sekali, tanpa pilihan "Run anyway". Beri tahu kami bila itu terjadi.

## 4. Folder penerbangan

Satu penerbangan adalah satu folder:

| Isi folder | Perlu |
|---|---|
| tepat satu berkas `.sbg`, satu `.hesai`, dan satu `.ys` | ya |
| `calibration\LiDAR\` berisi satu berkas `.profile` | ya, kecuali Anda memilih berkas sendiri di Pengaturan |
| `calibration\Camera\` berisi satu berkas `.camera` | untuk warna dari foto |
| `EmbeddedCameraPhotos\` berisi foto `.jpg` | untuk warna dari foto |
| satu berkas observasi base station (`.obs`, atau RINEX seperti `.26o`) | untuk trajektori sendiri, kecuali berkasnya dipilih di aplikasi |

Jangan ganti nama atau ubah berkas mentah.

## 5. Proyek pertama

Aplikasi terbuka dalam bahasa Indonesia. Bahasa diganti di **Pengaturan** (ikon roda gigi, kiri bawah) > **Umum** > **Bahasa**. Biarkan **Folder alat RTKLIB (opsional)** kosong.

Setiap kolom jalur punya tombol **Pilih...**. Jalur lengkap juga bisa diketik atau ditempel (di Explorer, tahan Shift, klik kanan folder, **Copy as path**), atau folder diseret ke jendela. Menyeret berkas `.sbg`, `.hesai`, atau `.ys` menambahkan folder yang memuatnya.

1. Di beranda pilih **Proyek baru**. Di kartu yang muncul isi **Nama proyek** dan **Lokasi** (bawaan `Documents\RUSTATION`); baris di bawahnya menunjukkan folder yang akan dibuat. Lalu **Buat proyek**. Lain kali pakai **Buka proyek**, atau klik kartu proyeknya. Klik kanan kartu, atau tombol **...**, untuk menghapusnya dari daftar (folder tidak dihapus). Tanggal di kartu dalam UTC.
2. **Folder keluaran (jalur lengkap)**: bawaannya folder `output` di dalam folder proyek.
3. Pilih ikon **Tambah penerbangan** di kiri dan pilih satu atau beberapa folder penerbangan (atau ketik di **Folder penerbangan, satu jalur lengkap per baris** lalu pilih **Tambah**). Peringatan berawalan "Masalah:" berarti ada berkas yang tidak ada atau ganda.
4. Buat trajektori sendiri untuk pekerjaan survei: pilih penerbangan di panel kiri, lalu **Generate SBET (PPK + INS)** (ikon satelit di kiri). Tanpa langkah ini yang dipakai adalah EKF real-time dari berkas `.sbg`, hanya untuk melihat cepat (sekitar 1,7 m RMSE tinggi pada satu penerbangan uji).
   - Halaman **1. Base**: isi base station (bagian 6).
   - Halaman **2. Payload**: lever arm antena GNSS dibaca dari berkas `.ys`. Biarkan **SNR mask** bawaan kecuali Anda tahu alasannya; ia membuang sinyal satelit yang lemah, misalnya di bawah pohon.
   - Halaman **3. Ekspor**: folder tempat berkas ditulis (bawaan `<proyek>\sbet`; berkas diberi nama penerbangan, dan proses berikutnya menghasilkan `<nama>_2.sbet`, tidak menimpa) dan status alat RTKLIB. Bila penerbangan lain memakai base yang sama, centang **Buat juga untuk penerbangan lain dengan base yang sama**. Berkas observasi yang Anda pilih dipakai untuk semuanya; bila kolomnya kosong, tiap penerbangan memakai berkas di foldernya sendiri, atau berkas penerbangan lain bila foldernya tidak punya (bagian 6). Masalah dan peringatan tiap penerbangan tampil di bawah namanya.
   - **Proses SBET**. Setelah selesai, kartu **SBET selesai** menawarkan **Buka laporan**, dan penerbangan memakai SBET itu. **Batal** pada wizard membuang isian.
   - Dengan trajektori ini, pada satu penerbangan uji terukur selisih tinggi tetap sekitar 0,2 m; penyebabnya belum diketahui. Karena itu tinggi untuk survei memerlukan titik kontrol (strip adjustment plus berkas GCP, bagian 8) dan titik cek yang independen.
5. Sudah punya SBET (misalnya dari CloudStation atau POSPac)? Pakai **Muat SBET...** (ikon di bawahnya, atau menu penerbangan) dan pilih berkas `.sbet` atau `.out`. Berkas yang mencakup kurang dari separuh penerbangan ditolak. **Pakai trajektori .sbg** di menu penerbangan kembali ke EKF.
6. Bila perlu: **Strip adjustment** (bagian 8) dan **Pewarnaan** (bagian 9).
7. Pilih **Proses** (bawah panel kiri; semua penerbangan yang belum selesai). Jendela progres menampilkan langkahnya; **Batalkan** menghentikan proses. Penerbangan yang sudah selesai dilewati lain kali.
8. Klik penerbangan yang selesai untuk melihat point cloud di tampilan 3D. Semua penerbangan proyek yang selesai tampil bersama. Angka-angkanya ada di **Hasil <nama>** (ikon di bawah penerbangan).

### Berkas proyek (.rstn)

Setiap proyek disimpan sebagai `<nama proyek>.rstn` di folder proyek. Berkas itu memuat pengaturan dan daftar penerbangan, bukan data penerbangan. Di Windows, klik ganda berkas `.rstn` untuk membukanya di RUSTATION; aplikasi memeriksa pendaftaran ini setiap kali dijalankan, untuk pengguna Anda saja, dan klik ganda mengikuti salinan yang terakhir dijalankan. Karena itu ekstrak zip dulu ke folder tetap; jangan jalankan aplikasi dari dalam zip. Isi variabel lingkungan `RUSTATION_NO_FILE_TYPE` bila Anda tidak mau aplikasi mendaftarkannya. Bila program lain yang membukanya, klik kanan, pilih **Open with**, lalu RUSTATION. Berkas juga bisa diseret ke jendela saat beranda terbuka. Proyek dari versi lama (`rustation-project.yaml`) tetap terbuka; setelah disimpan muncul berkas `.rstn` dan berkas lama dibiarkan. Versi lama RUSTATION tidak bisa membuka `.rstn`. Jangan buka proyek yang sama di dua jendela: simpanan terakhir menimpa yang lain. **Jangan kirim berkas ini ke orang lain**: ia memuat koordinat base dan nilai kalibrasi.

### Penerbangan sebelum diproses

Begitu sebuah penerbangan dipilih, trajektorinya digambar di tampilan 3D, dibaca dari berkas `.sbg`. Tidak perlu memproses dulu. Trajektori penerbangan lain di zona UTM yang sama tampil sebagai garis redup.

Penerbangan yang areanya lebih dari 1 km dari penerbangan lain di proyek diberi peringatan beserta jaraknya: mungkin folder dari lokasi lain ikut terpilih. Bila ukuran kelompoknya sama, misalnya hanya ada dua penerbangan, semuanya diberi peringatan karena aplikasi tidak tahu mana yang benar. Penerbangan di zona UTM lain juga diberi tanda. Keduanya hanya peringatan; penerbangan tetap bisa diproses.

Penerbangan dari folder yang namanya sama (misalnya `Hari1\YS-0001` dan `Hari2\YS-0001`, tanpa membedakan huruf besar) diberi nama `YS-0001` dan `YS-0001_2`, dan keduanya diberi peringatan: berkasnya hanya dibedakan akhiran seperti itu. Agar mudah dibedakan, ganti nama salah satu folder lalu tambahkan ulang. Di proyek dengan beberapa penerbangan, penerbangan yang namanya sama dengan nama proyek juga diberi peringatan: laporan strip gabungan lalu bernama `<proyek>_combined_strip_report.pdf`. Semuanya hanya peringatan.

- Di bawah penerbangan di panel kiri ada jalur surveinya (J01, J02 ...) dan grup tertutup **Transit** (T01 ...: belokan dan transit). Klik satu jalur di sana atau di tampilan 3D untuk menampilkannya sendiri; klik lagi atau tekan Escape untuk menampilkan semua. Bila point cloud sudah dimuat, hanya titik jalur itu yang tersisa.
- **Timeline** di bawah tampilan 3D punya penanda waktu merah: klik atau seret di sumbu waktu, atau pakai tombol panah (1 detik, 10 detik dengan Shift). Titik merah menunjukkan posisinya di trajektori. Tanpa jalur terpilih hanya sumbu waktu seluruh penerbangan yang tampil.
- Kartu **Info penerbangan** di kanan atas berisi angka-angka penerbangan. Bilah di atas tengah berisi ikon tampak atas, perspektif, paskan, grid tanah, warna titik, dan ukuran titik; arahkan mouse untuk melihat namanya. Bilah di dasar jendela menunjukkan yang sedang dikerjakan program.
- Setiap baris pohon punya menu (tombol titik tiga atau klik kanan). Menu penerbangan memuat SBET, kembali ke trajektori `.sbg`, membuka laporan trajektori, membuka folder hasilnya, atau menghapusnya dari daftar. Menu proyek berisi **Buka folder proyek**, **Folder keluaran...**, dan **Tambah lewat jalur folder...**. Di kartu terakhir itu, **Pilih...** menambahkan folder ke daftar dan **Tambah** mengimpornya. Folder keluaran hanya berubah bila Anda menekan **Simpan**. Ikon di bawah penerbangan terpilih: proses lagi, hasil, hasil strip adjustment, dan buka folder hasil.

#### Memilih dan menyunting jalur

- **Jalur yang diproses.** Selama strip adjustment mati: bila Anda mengubah rentang minimal satu jalur survei, **hanya jalur yang diubah itu** yang diproses; bila tidak ada yang diubah, semua jalur survei diproses. Tooltip tombol **Proses** menyebut penerbangan yang dipilih dan jalur yang diproses; bilah status mengatakannya setelah rentang diubah. Penerbangan yang sudah selesai memerlukan **Proses lagi** agar perubahan dipakai. Dengan strip adjustment, yang diproses adalah jalur yang dicentang di dialognya (bagian 8). Proyek lama yang punya jalur tanpa centang kini memproses semua jalurnya selama strip adjustment mati.
- **Hanya titik di dalam jalur yang diproses yang ditulis ke point cloud.** Belokan dan transit tidak ikut, kecuali Anda menjadikannya jalur survei (menu jalur: **Jadikan jalur survei**). Sebaliknya **Jadikan transit** mengeluarkan jalur, dan **Kembali ke otomatis** membatalkan perubahan.
- Tiap jalur survei di trajektori penerbangan yang terpilih punya warna sendiri, juga pada ikonnya di daftar penerbangan (berulang setelah 8 jalur; lebih redup bila tidak akan diproses); belokan dan transit abu-abu. Transit yang dijadikan jalur survei ikut berwarna, dan warna jalur sesudahnya ikut bergeser karena nomornya berubah.
- Klik satu jalur: timeline menampilkan jalur itu dengan sedikit waktu di kiri dan kanannya. Seret gagang di ujung untuk mengubah awal atau akhir, atau seret bagian tengah untuk menggeser seluruhnya. Ikon magnet mematikan atau menyalakan tempel ke batas jalur. Dengan keyboard, fokuskan gagang lalu tekan panah (0,1 detik; 1 detik dengan Shift). Ikon **Reset jalur** mengembalikan rentang otomatis, **Tampilkan semua** kembali ke seluruh penerbangan.
- Setelah jalur yang diproses atau rentangnya diubah, hasil lama ditandai usang dan muncul ikon **Proses lagi** di bawah penerbangan. Sampai diproses lagi, nomor J di point cloud lama bisa berbeda dari yang di timeline.

Trajektori yang digambar adalah solusi waktu nyata dari sensor, jadi hasil yang dibuat dengan trajektori sendiri (PPK) bisa sedikit bergeser darinya.

Berkas kalibrasi dipilih di **Pengaturan** (ikon roda gigi) > **LiDAR** dan **Kamera**. Biasanya tidak perlu diubah: berkas di folder penerbangan (bertanda **Bawaan**) dipakai otomatis. Klik berkas di daftar, atau **Pilih berkas...**, untuk memakai yang lain; berkas itu berlaku untuk semua penerbangan proyek. Bila folder penerbangan memuat beberapa berkas, klik salah satu. Untuk mengganti nilai, buka **Ubah nilai secara manual (lanjutan)** dan pilih **Ketik nilai** atau berkas penimpaan YAML. Nilai LiDAR yang diketik menggantikan pemasangan semua beam; isi keenamnya atau kosongkan semua. Perubahan di Pengaturan baru berlaku setelah **Simpan**.

Di beranda, tanpa proyek terbuka, berkas yang Anda pilih di halaman yang sama diingat aplikasi dan dipakai setiap proyek **baru**, juga bila folder penerbangannya punya berkas kalibrasi sendiri. Proyek yang sudah ada tidak berubah. **Hapus pilihan** kembali ke berkas otomatis. Yang diingat adalah lokasi berkas, jadi pilih lagi bila berkasnya dipindah.

Pengaturan berlaku untuk seluruh proyek. Di dalam dialog, **Pengaturan untuk** memberi satu penerbangan pengaturan pewarnaan sendiri. Pengaturan trajektori selalu milik tiap penerbangan (Generate SBET atau Muat SBET). Setelah ada perubahan, muncul **Proses lagi: <nama>**; hasil lama tetap disimpan.

**Pengaturan** > **Umum** > **Hapus titik outlier saat proses** (perlu proyek terbuka) menyala secara bawaan dan berlaku setelah **Simpan**. Titik terpencil, misalnya pantulan jauh di bawah tanah atau di atas permukaan, tidak ditulis ke hasil, jadi tampilan 3D dan ekspor sama-sama bersih. Gugusan palsu yang rapat, seperti kawanan burung atau kelompok multipath, tetap ada. Tepi sapuan yang jarang bisa kehilangan titik. Data mentah tidak disentuh, dan proses lebih lama karena berkas mentah dibaca sekali lagi. Penerbangan yang diproses sebelumnya, atau dengan pilihan lain, menampilkan **Proses lagi**.

Folder hasil juga memuat `<penerbangan>_view.las`, salinan kecil yang hanya dipakai agar hasil cepat tampil di 3D. Berkas itu boleh dihapus; aplikasi lalu membaca berkas penuh.

### Penerbangan lama

Beranda punya tab kedua, **Penerbangan lama**. Tekan **Tambah folder data** dan pilih folder yang berisi penerbangan lama. RUSTATION mencari folder penerbangan sampai 3 tingkat di bawahnya (paling banyak 5000 folder per pemindaian; bila batas itu tercapai, layar mengatakannya) dan menampilkannya dari yang terbaru, dengan tanggal dan jam UTC, ukuran, ada tidaknya berkas SBET atau LAS/LAZ di folder penerbangan, dan proyek terakhir yang sudah memuatnya. Kolom cari menyaring daftar. Centang penerbangan yang diinginkan, tekan **Tambah ke proyek**, lalu pilih proyek terakhir atau **Proyek baru**. Menghapus folder data dari daftar, atau apa pun di tab ini, tidak pernah mengubah berkas di disk.

### Melihat isi kalibrasi

Di samping daftar, halaman **LiDAR** dan **Kamera** menampilkan isi berkas terpilih: nama, tanggal kalibrasi, boresight dan lever arm, tabel per beam, serta intrinsik kamera. Angka di nama berkas dan nomor seri disembunyikan. Nilai kalibrasi bersifat sensitif: berhati-hatilah dengan tangkapan layar.

## 6. Koordinat base station

Nilai yang salah di sini menggeser seluruh hasil. Periksa setiap kolom.

- **Lintang** dan **Bujur** (WGS84): derajat desimal, atau derajat, menit, detik. Lintang selatan dan bujur barat bernilai negatif, atau diakhiri huruf S atau B (huruf yang diterima: N/S/E/W atau U/S/T/B). Desimal memakai titik.
- **Nama BM**: boleh dikosongkan, untuk catatan Anda; disimpan di proyek dan tampil di laporan SBET. Selama kosong, kolom menampilkan nama berkas base.
- **Tinggi (meter)** dan jenisnya (pilih dari daftar):
  - **Tinggi elipsoid**: tinggi dari GNSS.
  - **Tinggi ortometrik**: tinggi dari muka laut rata-rata. Anda juga perlu geoid N: **Ambil geoid N dari berkas .sbg**, atau **Ketik geoid N** (tinggi elipsoid dikurangi tinggi ortometrik).
    Pakai N dari model geoid yang sama dengan yang dipakai membuat tinggi ortometrik Anda. Nilai di berkas `.sbg` adalah model bawaan sensor di area terbang: pakai hanya bila base berjarak paling jauh beberapa kilometer dari penerbangan.
- Posisi yang dimaksud adalah **titik di tanah**.
- **Tinggi antena**: jarak tegak dari titik di tanah ke antena. Selalu diketik. Isi 0 hanya bila koordinat Anda sudah di antena. Aplikasi membandingkannya dengan tinggi di header RINEX dan menyatakan sama atau berbeda; perbedaan hanya peringatan, dan tinggi yang Anda ketik yang dipakai. **Acuan tinggi antena** adalah ARP.
- **Observasi base (RINEX)**: kosongkan untuk memakai satu-satunya berkas di folder penerbangan. Kolom menampilkan berkas mana itu. Bila folder penerbangan tidak punya berkas, **Generate SBET** mencari di folder penerbangan lain dalam proyek dan mengambil berkas yang mencakup seluruh penerbangan dan posisi header-nya paling jauh 30 km darinya. Kolom dan baris di bawahnya menyebut nama berkas dan folder penerbangan asalnya; tiap kali dijalankan lagi, berkasnya dicari ulang. Bila lebih dari satu berkas cocok, pilih sendiri. **Proses** tidak mencari di folder lain. Baris di bawah jendela memberi peringatan bila tidak ada atau lebih dari satu, atau observasinya tidak mencakup seluruh penerbangan.
- **Datum**: arahkan penunjuk ke pilihan untuk melihat artinya. Catatan untuk Anda, disimpan di proyek. Tidak ada transformasi; point cloud berada di datum koordinat yang Anda ketik.
- Anda bisa menempel `lintang, bujur` atau `lintang, bujur, tinggi` di kolom lintang; bujur ikut diganti, begitu juga tinggi; bila tempelan tanpa tinggi, kolom tinggi dikosongkan supaya dua stasiun tidak tercampur.

Posisi yang diketik dibandingkan dengan posisi perkiraan di header RINEX. Lintang atau bujur bertanda berlawanan menghentikan proses bila area terbang membenarkan kesalahannya; selain itu hanya peringatan. Jarak lebih dari 1 km, atau sama persis dengan posisi header, memberi peringatan. Peringatan tampil di kiri bawah jendela (yang terpenting dulu; arahkan penunjuk untuk melihat semua). Baseline ke area terbang tampil di samping bujur, merah bila di atas 30 km.

Bila base lebih dari 100 km dari penerbangan, proses berhenti dan menyebut kesalahan yang mungkin (tanda lintang atau bujur, atau keduanya tertukar).

## 7. Berkas GCP

Berkas teks biasa, paling besar 1 MiB. Baris pertama `ID X Y Z`. Lalu satu titik per baris, dipisah spasi atau tab, desimal memakai titik. Nama titik tidak boleh mengandung spasi:

```text
ID X Y Z
<nama> <easting> <northing> <tinggi elipsoid>
```

X dan Y adalah easting dan northing UTM (WGS84) di zona yang sama dengan keluaran. Z adalah tinggi **elipsoid**, bukan tinggi dari muka laut.

## 8. Strip adjustment dan GCP

Pilih penerbangan, lalu buka **Strip adjustment**.

- **Jalur**: centang jalur yang diikutkan (**Semua**, **Tidak ada**). Kotak centang ini hanya berlaku untuk proses dengan strip adjustment; jalur yang tidak dicentang tidak masuk point cloud. Perlu paling sedikit 2 jalur.
- **Pakai GCP** (opsional): pilih berkasnya; jumlah titik yang terbaca ditampilkan. Baris pertama berkas harus persis `ID X Y Z`.
- **Pakai strip adjustment** (paling atas) menyalakan atau mematikannya. **Jalankan** selalu menyalakannya, menyimpan, dan langsung memproses penerbangan itu. **Simpan** hanya menyimpan yang tampil. Adjustment menyamakan tinggi antar jalur yang bertumpang dan mengoreksi boresight sensor, sehingga waktu proses sekitar dua kali lipat. Hanya efek tinggi yang dimodelkan.
- **Metode** (di bawah kotak itu): **Robust** (bawaan) untuk area dengan banyak jalur. **Precise** juga mengoreksi galat tinggi yang berubah sepanjang jalur, kira-kira tiap 10 detik, untuk koridor dengan jalur sedikit dan panjang. Bila tampalan sedikit, Precise bisa mengikuti medan asli atau derau dengan kurang aman, jadi periksa hasilnya lewat angka-angkanya.
- **Batas sudut pindai** (di dialog yang sama): hanya titik sampai sudut ini yang ditulis. Kosongkan untuk semua.
- Strip adjustment, GCP, dan batas sudut pindai berlaku untuk seluruh proyek. **Hapus koreksi** menghilangkan centang adjustment (tekan **Simpan** untuk menyimpannya); tidak ada berkas yang dihapus.
- Tanpa strip adjustment, GCP hanya memeriksa point cloud. Dengan adjustment, GCP juga menggeser tingginya, sehingga RMSE GCP **bukan** uji akurasi yang independen. Sisihkan beberapa titik cek di luar berkas dan periksa sendiri di perangkat lunak GIS atau CAD.

Setelah selesai, ikon **Hasil strip adjustment: <nama>** muncul di bawah penerbangan. Dialognya menampilkan angka sebelum dan sesudah, tabel per jalur, dan tombol untuk membuka atau menyimpan laporan PDF. Hasil dari versi lama punya laporan HTML, yang tetap bisa dibuka. Susunan laporan sama dengan atau tanpa GCP: ukuran utama, ringkasan proyek, selisih antar strip (keseluruhan dan per strip, sebelum dan sesudah), titik kontrol, dan istilah (teks laporan berbahasa Inggris). Laporan tidak mencetak nilai koreksi.

**Beberapa penerbangan.** Bila proyek berisi dua penerbangan atau lebih, aplikasi menyelesaikan strip adjustment-nya bersama secara otomatis; tidak ada yang perlu dipilih. Menjalankan salah satunya memproses semuanya lagi, karena koreksinya ikut berubah. Dialog strip adjustment menampilkan daftar penerbangannya. Penerbangan yang tidak bertampalan dengan yang lain, atau berada di zona UTM lain, disesuaikan sendiri dan hanya punya laporannya sendiri. Laporan gabungan ditulis ke `<proyek>\strip_adjustment\<nama proyek>_strip_report.pdf` (bila ada beberapa kelompok `_strip_report_1.pdf`, dan seterusnya) dan bisa dibuka dari dialog hasil. Penerbangan yang tidak bisa disesuaikan ditandai gagal beserta alasannya; yang lain tetap selesai. Menambah atau menghapus penerbangan menandai hasil lama usang.

## 9. Pewarnaan

Buka **Pewarnaan**, pilih **Sumber warna point cloud**, lalu klik **Jalankan**. Hasilnya tampil berwarna di 3D.

- **Pengaturan untuk** = **Seluruh proyek**: semua penerbangan yang perlu diproses satu per satu, yaitu yang belum selesai atau yang hasilnya dibuat dengan pengaturan atau jalur lain. Daftar di halaman itu menyebut tiap penerbangan: akan diproses, sudah sesuai (dilewati), tanpa warna, atau masalahnya. Penerbangan bermasalah ditinggalkan dan yang lain tetap diproses. Penerbangan yang disesuaikan bersama (strip adjustment) diproses bersama, atau ditinggalkan bersama.
- **Pengaturan untuk** = satu penerbangan: hanya penerbangan itu yang diproses ulang.

- **Tanpa warna** (bawaan).
- **Foto udara dari penerbangan**: butuh foto dan satu berkas kalibrasi kamera (`.camera`). Kosongkan kolomnya untuk memakai `EmbeddedCameraPhotos` dan berkas di `calibration\Camera` milik penerbangan. **Latensi foto** 0.25 detik bila kosong. Ukuran foto harus sama dengan ukuran citra di kalibrasi. Pakai set `.jpg` asli yang lengkap, tanpa ada yang dihapus. Bila foto disimpan di luar folder penerbangan, isi foldernya di pengaturan pewarnaan sendiri tiap penerbangan.
- **Ortomosaik (GeoTIFF)**: GeoTIFF RGB, 8 atau 16 bit, di **zona UTM (WGS84) yang sama** dengan keluaran. Dengan **Seluruh proyek**, satu berkas mewarnai semua penerbangan, jadi harus mencakup area semuanya; titik di luarnya tetap tanpa warna (hitam). Untuk penerbangan yang punya berkas sendiri, pilih penerbangan itu di **Pengaturan untuk**.

Batasan:

- Halangan belum ditangani: atap dan tajuk pohon bisa mewarnai tanah di bawahnya.
- Tidak ada pencampuran atau koreksi warna antar foto.
- Titik yang tidak terlihat foto mana pun, atau di luar ortomosaik, berwarna hitam.
- Seluruh ortomosaik ditampung di memori; batasnya 4 GiB setelah didekompresi. Turunkan resolusi atau potong berkasnya bila lebih besar.
- Pemrosesan berwarna jelas lebih lama.

## 10. Membaca hasil

Tiap proses membuat folder baru `<keluaran>\<nama penerbangan>\` (lalu `<nama>_2`, dan seterusnya); hasil lama tidak pernah ditimpa. Isinya `<nama>.laz`. Dengan trajektori sendiri juga `<nama>.sbet`, laporannya `<nama>_sbet_report.pdf` (memuat koordinat base station), berkas akurasi `<nama>_smrmsg.out`, dan folder kerja `<nama>_ppk` (memuat posisi base). Dengan nilai kalibrasi yang diketik juga `<nama>_overrides.yaml` (nilai kalibrasi). Dengan strip adjustment, `<nama>_adjust.txt` (koreksi, yang merupakan nilai kalibrasi) dan laporan strip adjustment `<nama>_strip_report.pdf` dipindah ke `<proyek>\strip_adjustment\`, dengan nama folder hasilnya (`<nama>_2_...` untuk hasil berikutnya); bila tidak bisa dipindah, keduanya tetap di samping awan titik. SBET dari **Generate SBET** beserta berkas pendampingnya masuk langsung ke `<proyek>\sbet\`. Hasil versi lama tetap di tempatnya dan masih bisa dibuka. Jangan bagikan `<nama>_ppk`, `<nama>_overrides.yaml`, atau `<nama>_adjust.txt`.

Sistem koordinat point cloud: **UTM WGS84**, zona dipilih dari penerbangan, tinggi adalah tinggi **elipsoid**. Bila proyek Anda memakai tinggi ortometrik atau datum lain, konversikan di perangkat lunak GIS atau CAD.

Angka di **Hasil** (nama angka berbahasa Inggris):

| Angka | Arti |
|---|---|
| `points_written`, `crs` | jumlah titik dan kode EPSG |
| `rover_l1_obs_masked_pct` | bagian pengamatan L1 rover dengan SNR di bawah mask, termasuk satelit rendah yang memang tidak dipakai |
| `ppk_fix_pct` | persentase epoch GNSS dengan solusi fix; nilai rendah berarti trajektori lemah |
| `sep_h_rms_m`, `sep_v_rms_m` | selisih solusi maju dan solusi terhaluskan; makin kecil makin baik |
| `sigma_h_mean_m`, `sigma_v_mean_m` | perkiraan ketidakpastian posisi menurut filter, bukan akurasi terukur |
| `strip_before_rmse_dz_m`, `strip_rmse_dz_m` | ketidakcocokan tinggi antar jalur sebelum dan sesudah adjustment |
| `gcp <n>: points ... dz_m`, `gcp_rmse_dz_m` | tinggi point cloud dikurangi tinggi GCP; `none` berarti titik di dekat GCP terlalu sedikit |
| `gcp_used`, `adjust_gcp_used` | jumlah GCP yang punya cukup titik (minimal 5 dalam 0,5 m) untuk pemeriksaan, dan untuk ikatan tinggi strip adjustment |
| `points_colored`, `points_uncolored` | dengan pewarnaan: banyaknya titik yang mendapat warna |

Setelah setiap proses dengan berkas GCP, periksa `gcp_used` dan, dengan strip adjustment, `adjust_gcp_used`: keduanya harus di atas 0 dan sama dengan jumlah titik di berkas. GCP yang titik di sekitarnya terlalu sedikit dilewati tanpa galat. Angka 0 biasanya berarti zona UTM salah, kolom X dan Y tertukar, atau titik di luar area terbang; dengan `adjust_gcp_used: 0` tinggi **tidak** diikat ke GCP mana pun.

Tampilan 3D menampilkan hasil semua penerbangan proyek yang selesai, bersama-sama. Batas 5 juta titik yang ditampilkan dibagi di antara mereka. Penerbangan di zona UTM yang berbeda dari penerbangan terpilih tidak ikut tampil. Perbedaan tinggi antar penerbangan hanya dikoreksi oleh strip adjustment. Saat satu jalur ditampilkan sendiri, penerbangan lain disembunyikan.

Di tampilan 3D, ikon di atas adalah **Tampak atas**, **Perspektif**, **Paskan**, dan **Grid tanah**, diikuti menu warna titik (tinggi, intensitas, jalur terbang, nomor return, atau RGB) dan menu ukuran titik (otomatis, 1 px, atau 2 px). Klik satu jalur untuk menampilkannya sendiri; **Tampilkan semua** di timeline mengembalikan.

### Ekspor ke LAS atau LAZ

**Ekspor LAS/LAZ** (ikon di kiri bawah, di atas Pengaturan) menulis hasil penerbangan yang selesai ke folder pilihan Anda, sebagai LAS atau LAZ. Centang penerbangan, pilih format dan folder tujuan, lalu **Ekspor**. Berkas yang sudah ada dibiarkan kecuali Anda mencentang **Timpa berkas yang sudah ada**. Hasil asli tidak diubah. Berkas LAS beberapa kali lebih besar daripada LAZ.

Bila dua penerbangan atau lebih dicentang, **Gabungkan jadi satu berkas** menulisnya sebagai satu berkas LAS atau LAZ bernama `<proyek>_merged` (nama bisa diubah). Penggabungan hanya menyatukan titik: beda tinggi antar penerbangan tidak dikoreksi. Nomor jalur terbang penerbangan kedua dan seterusnya digeser supaya jalurnya tetap berbeda. Hasil berwarna dan tanpa warna, atau zona UTM yang berbeda, tidak bisa digabung.

## 11. Masalah yang sering terjadi

| Yang terlihat | Tindakan |
|---|---|
| "Masalah: berkas .ys tidak ada" (atau `.sbg`, `.hesai`), atau "ada lebih dari satu berkas" | Folder penerbangan harus berisi tepat satu dari tiap jenis. |
| "Program pemroses tidak ditemukan" | `rustation.exe` harus di samping `rustation-gui.exe`. Pasang ulang programnya, atau ekstrak ulang seluruh zip. |
| Alat RTKLIB tidak ditemukan | Biarkan folder `rtklib` di samping program, dan kosongkan pengaturan folder RTKLIB. |
| "Lengkapi pengaturan dulu" | Lihat pesan yang menyertainya dan pesan di bawah kolom. |
| Posisi base lebih dari 100 km dari penerbangan | Periksa tanda lintang dan bujur, dan apakah keduanya tertukar. |
| Tinggi antena tidak ada di header RINEX | Buka **Generate SBET** dan ketik tinggi antena. |
| Berkas observasi base tidak ada, atau lebih dari satu | Pilih berkasnya di **Observasi base (RINEX)**. |
| "baris pertama harus persis: ID X Y Z" | Perbaiki berkas GCP (bagian 7). |
| Ortomosaik ditolak karena sistem koordinatnya | Ekspor ulang di zona UTM WGS84 keluaran (pesannya menyebut kedua kode EPSG). |
| Pewarnaan foto berhenti karena jumlah event dan foto | Jumlah foto tidak cocok dengan event kamera di berkas `.sbg`. Periksa apakah ada foto yang dihapus atau ditambah. |
| "terputus, jalankan lagi" | Proses terpotong. Pilih **Proses**. |
| Aplikasi melaporkan folder yang belum selesai di folder keluaran | RUSTATION tidak menghapusnya. Periksa, lalu hapus sendiri. Folder itu bisa memuat posisi base. |

## 12. Baris perintah

`rustation.exe` mengerjakan hal yang sama tanpa jendela. Di PowerShell, di folder hasil ekstrak:

```powershell
.\rustation.exe --help
.\rustation.exe info <folder_penerbangan>
.\rustation.exe ppk <folder_penerbangan> -o out.pos --base-llh <lat,lon,h>
.\rustation.exe sbet <folder_penerbangan> -o out.sbet --base-llh <lat,lon,h>
.\rustation.exe process <folder_penerbangan> -o out.laz --trajectory out.sbet
.\rustation.exe convert out.laz -o out.las
```

`convert` menulis ulang point cloud buatan RUSTATION sebagai LAS atau LAZ (dipilih ekstensi `-o`) tanpa mengubah titik atau sistem koordinatnya. Berkas yang sudah ada tidak ditimpa kecuali dengan `--overwrite`; `--progress` menampilkan persentase. Berkas LAS beberapa kali lebih besar daripada LAZ, jadi periksa ruang disk.

`rustation merge a.laz b.laz -o gabung.laz` menulis beberapa hasil menjadi satu berkas. Beda antar penerbangan tidak dikoreksi, dan nomor jalur terbang (`point_source_id`) masukan kedua dan seterusnya digeser; laporannya menyebut tiap geseran. `--overwrite` dan `--progress` sama seperti `convert`.

`sbet` juga menulis `out_sbet_report.pdf` di samping `out.sbet`: halaman ringkasan, data yang diimpor, pengaturan proses, datum, base station, status IMU, diagram lingkaran jenis solusi, tabel akurasi dan separasi, grafik sikap, kecepatan, posisi, dan mutu INS, gambar lintasan, dan berkas yang diekspor (teks laporan berbahasa Inggris). Label hijau **Valid** atau **Good** hanya berarti data IMU tidak bercelah lebih dari 50 ms dan berkas observasi GNSS mencakup lintasan; label kuning **Check** berarti salah satunya tidak terpenuhi, dan `-` berarti tidak bisa diperiksa (misalnya berkas base RINEX 2). Label itu bukan penilaian akurasi. **Laporan memuat koordinat base station**, jadi periksa sebelum dibagikan. Lintasan dan tinggi digambar relatif terhadap awal, tetapi bersama koordinat base grafiknya bisa mengungkap lokasi penerbangan. Laporan tidak memuat lever arm atau nama berkas masukan. Angka akurasinya adalah perkiraan filter sendiri, bukan akurasi terukur. `--base-name <teks>` menulis nama BM di laporan.

Laporan juga punya halaman per satelit: jumlah satelit yang terlacak, dipakai, dan fixed (semua, lalu per konstelasi); untuk rover dan base station: pseudorange, fase pembawa, kekuatan sinyal, dan Doppler tiap satelit; elevasi, azimut, dan DOP (dihitung dengan satu jam penerima). RTKLIB hanya mencatat satelit yang lolos pemeriksaan L1, sehingga satelit yang dipakai lewat L2 saja (L1 lemah) tidak muncul: jumlah dipakai dan fixed bisa terlalu rendah dan DOP terlalu tinggi. Berkas yang tidak terbaca, misalnya RINEX 2 base, hanya menghilangkan bagiannya. Bersama koordinat base, grafik ini dapat mengungkap lokasi penerbangan, jadi perlakukan laporan seperti data penerbangan.

Opsi `process` yang berguna: `--gcp <berkas>`, `--adjust`, `--strips`, `--zone <misalnya 48S>`, `--scan-angle <derajat>`, `--remove-outliers` (tidak menulis titik terpencil; di aplikasi ini menyala secara bawaan), `--lines <berkas>` (jalur terbang sendiri, satu `<awal> <akhir>` per baris dalam detik GPS sejak 1980-01-06; hanya return di dalamnya yang ditulis; tidak bisa bersama `--from`/`--to`), `--calib <folder|.profile>`, `--overrides <yaml>`, `--color` (dengan `--photos`, `--camera-calib <folder|.camera>`, `--photo-latency`), `--ortho <berkas.tif>`, `--progress`. Opsi `ppk` dan `sbet`: `--base-obs`, `--base-height ellipsoid|orthometric` dengan `--geoid-n <meter>|sbg`, `--base-ant-h <meter>|header`, `--snr-mask <dB-Hz>|off`; `sbet` juga `--progress`. Beri tanda kutip pada jalur yang memuat spasi.

Strip adjustment atas beberapa penerbangan yang bertampalan memakai empat langkah dengan satu folder kerja. Pakai berkas `--gcp` dan opsi yang sama untuk semua penerbangan, dan beri berkas satu penerbangan `<nama>` yang sama.

1. Untuk tiap penerbangan: `rustation process <penerbangan> --ties <kerja>\<nama>.ties`.
2. `rustation adjust <kerja>` (`--method robust|precise`) menulis `<kerja>\<nama>_adjust.txt` untuk tiap penerbangan yang dapat disesuaikan.
3. Untuk tiap penerbangan itu: `rustation process <penerbangan> -o <keluaran.laz> --apply-adjust <kerja>\<nama>_adjust.txt --before <kerja>\<nama>.ties --ties <kerja>\<nama>.after.ties`.
4. `rustation adjust-report <kerja> --name <proyek>` menulis laporan gabungan di folder kerja.

Berkas `.ties` bersifat sementara dan memuat posisi: jangan dibagikan.

## 13. Batasan yang diketahui

- Hanya Windows. Hanya Qube 640 dengan XT32M2X.
- Ambang akurasi terhadap perangkat lunak acuan dan titik kontrol belum ditetapkan; tidak ada angka yang dijanjikan.
- Di bawah hutan lebat persentase fix PPK bisa turun.
- Dengan trajektori sendiri, pada satu penerbangan uji terukur selisih tinggi tetap sekitar 0,2 m, penyebabnya belum diketahui. Tinggi untuk survei memerlukan GCP (strip adjustment plus berkas GCP) dan titik cek yang independen.
- Pusat fase antena base dan rover tidak dimodelkan; ini bisa menggeser tinggi sekitar 5 sampai 15 cm.
- Satu zona UTM per penerbangan; pengecualian zona Norwegia dan Svalbard tidak diterapkan.
- Trajektori sendiri untuk penerbangan yang melewati batas minggu GPS belum didukung.
- Jangan membuka proyek yang sama di dua jendela.

## 14. Melaporkan masalah

Buat issue di https://github.com/ricoadtxx/rustation/issues (judul dan isi dalam bahasa Inggris bila bisa). Issue bersifat **publik**.

Kirim: versi (`.\rustation.exe --version`), versi Windows, langkah yang dilakukan, dan teks galatnya.

**Jangan** kirim: berkas penerbangan, foto, ortomosaik, berkas kalibrasi atau namanya, berkas GCP, berkas proyek `.rstn` atau `rustation-project.yaml` (memuat koordinat base dan nilai kalibrasi), folder hasil (termasuk `_ppk`, yang memuat posisi base), `_adjust.txt`, `_overrides.yaml`, atau tangkapan layar yang menampilkan peta, koordinat, nama klien, atau jalur folder. Hapus jalur folder, nama klien, tanggal, dan kode EPSG dari teks yang Anda salin.

## Lisensi

RUSTATION adalah perangkat lunak bebas berlisensi GPL-3.0 (`LICENSE`). Kode sumber: https://github.com/ricoadtxx/rustation, pada tag versi Anda. Folder `rtklib` berisi RTKLIB-EX 2.5.1 (BSD 2-clause, `LICENSE-RTKLIB.txt`). Lisensi komponen lain: `THIRD-PARTY.html`.
