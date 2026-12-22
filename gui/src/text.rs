//! Every user-visible string, in both languages (ADR-013).

use crate::flights::Stamp;
use crate::options::{Field, Problem};
use crate::viewer::SegmentKind;
use crate::yaml::{FileError, Reason};
use rustation_geo::GcpError;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    #[default]
    Id,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "id" => Some(Self::Id),
            "en" => Some(Self::En),
            _ => None,
        }
    }

    fn pick<'a>(self, id: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::Id => id,
            Self::En => en,
        }
    }
}

macro_rules! texts {
    ($($name:ident => ($id:literal, $en:literal),)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Text {
            $($name,)*
        }

        impl Text {
            pub const ALL: &[Self] = &[$(Self::$name),*];

            pub fn get(self, lang: Lang) -> &'static str {
                let (id, en) = match self {
                    $(Self::$name => ($id, $en),)*
                };
                match lang {
                    Lang::Id => id,
                    Lang::En => en,
                }
            }
        }
    };
}

texts! {
    AppName => ("RUSTATION", "RUSTATION"),
    Language => ("Bahasa", "Language"),
    Indonesian => ("Bahasa Indonesia", "Bahasa Indonesia"),
    English => ("English", "English"),
    Settings => ("Pengaturan", "Settings"),
    RtklibFolder => ("Folder alat RTKLIB (opsional)", "RTKLIB tools folder (optional)"),
    NewProject => ("Proyek baru", "New project"),
    ProjectName => ("Nama proyek", "Project name"),
    ProjectLocation => ("Lokasi (jalur lengkap)", "Location (full path)"),
    Browse => ("Pilih...", "Browse..."),
    FilterRinex => ("Observasi RINEX", "RINEX observation"),
    FilterGcp => ("Berkas GCP", "GCP file"),
    FilterTiff => ("GeoTIFF", "GeoTIFF"),
    FilterYaml => ("YAML", "YAML"),
    FilterAll => ("Semua berkas", "All files"),
    Projects => ("Proyek", "Projects"),
    NoProjects => ("Belum ada proyek", "No projects yet"),
    NoProjectsHint => (
        "Buat proyek baru, atau buka folder proyek yang sudah ada.",
        "Create a new project, or open the folder of an existing one."
    ),
    Create => ("Buat proyek", "Create project"),
    OpenProject => ("Buka proyek", "Open project"),
    Open => ("Buka", "Open"),
    Home => ("Beranda", "Home"),
    Colour => ("Pewarnaan", "Colouring"),
    PageColour => ("Sumber warna", "Colour source"),
    PaintNone => ("Tanpa warna", "No colour"),
    PaintPhotos => ("Foto udara dari penerbangan", "Aerial photos of the flight"),
    PaintOrtho => ("Ortomosaik (GeoTIFF)", "Orthomosaic (GeoTIFF)"),
    NotePhotos => (
        "Tiap penerbangan butuh foto udaranya dan satu berkas kalibrasi kamera (.camera). Bila kolom folder dikosongkan, dipakai folder EmbeddedCameraPhotos dan calibration/Camera di folder penerbangan. Foto milik satu penerbangan: bila penerbangannya lebih dari satu, isi folder yang berbeda di pengaturan pewarnaan sendiri tiap penerbangan. Fotonya harus set .jpg asli yang lengkap dari penerbangan itu, tanpa ada yang dihapus.",
        "Each flight needs its aerial photos and one camera calibration file (.camera). Left empty, the folders EmbeddedCameraPhotos and calibration/Camera of the flight folder are used. Photos belong to one flight: with several flights, set a different folder in each flight's own colouring settings. The photos must be the complete original .jpg set of the flight, none deleted."
    ),
    NoteLatency => (
        "Selang dari tanda waktu kamera sampai foto benar-benar diambil. Kosongkan untuk 0.25 detik.",
        "Delay from the camera time mark to the moment the photo is taken. Leave empty for 0.25 seconds."
    ),
    NoteOrtho => (
        "Berkas harus GeoTIFF RGB (8 atau 16 bit) di zona UTM WGS84 yang sama dengan keluaran, dan mencakup seluruh area survei. Ortomosaik dimuat utuh ke memori, paling besar 4 GiB setelah didekode (sekitar 0,4 km2 pada piksel 2 cm dengan kanal alpha).",
        "The file must be an RGB GeoTIFF (8 or 16 bit) in the same UTM zone (WGS84) as the output, and must cover the whole survey area. The orthomosaic is held in memory whole, at most 4 GiB decoded (about 0.4 km2 at 2 cm pixels with an alpha band)."
    ),
    NoteColourCost => (
        "Pemrosesan berwarna jelas lebih lama; dengan foto udara butuh sekitar 2 GB memori. Halangan belum ditangani: atap dan tajuk pohon bisa mewarnai tanah di bawahnya.",
        "Coloured processing takes clearly longer; with aerial photos it needs about 2 GB of memory. There is no occlusion handling yet: roofs and tree crowns can colour the ground below them."
    ),
    SearchProjects => ("Cari proyek", "Search projects"),
    NoMatch => ("Tidak ada proyek yang cocok.", "No project matches."),
    PastFlights => ("Penerbangan lama", "Past flights"),
    AddDataFolder => ("Tambah folder data", "Add data folder"),
    RemoveFromList => ("Hapus dari daftar", "Remove from the list"),
    Rescan => ("Pindai ulang", "Rescan"),
    NoDataFolder => ("Belum ada folder data", "No data folder yet"),
    NoDataFolderHint => (
        "Tambahkan folder yang berisi penerbangan lama. Isinya hanya dibaca, tidak diubah.",
        "Add a folder that holds past flights. It is only read, never changed."
    ),
    Scanning => ("Memindai...", "Scanning..."),
    NoFlightFound => (
        "Tidak ditemukan penerbangan (folder dengan tepat satu .sbg, .hesai, dan .ys, paling dalam 3 tingkat).",
        "No flight found (a folder with exactly one .sbg, .hesai and .ys, at most 3 levels down)."
    ),
    NoFlightMatch => ("Tidak ada penerbangan yang cocok.", "No flight matches."),
    SearchFlights => ("Cari penerbangan", "Search flights"),
    ColumnFlight => ("Penerbangan", "Flight"),
    ColumnDate => ("Waktu (UTC)", "Time (UTC)"),
    ColumnSize => ("Ukuran", "Size"),
    ColumnSbet => ("SBET", "SBET"),
    ColumnLas => ("LAS", "LAS"),
    ColumnProjects => ("Proyek", "Projects"),
    Yes => ("ada", "yes"),
    AddToProject => ("Tambah ke proyek", "Add to project"),
    ViewFolder => ("Folder kalibrasi yang dilihat", "Calibration folder to view"),
    ViewProjectFolder => ("Kembali ke folder proyek", "Back to the project's folder"),
    NoteView => (
        "Hanya untuk dilihat: nilai dibaca dari berkas, tidak disimpan dan tidak diubah.",
        "For viewing only: the values are read from the files, not stored and not changed."
    ),
    NoteViewOverride => (
        "Penimpaan kalibrasi sedang aktif: pemrosesan memakai nilai yang ditimpa, bukan hanya isi berkas ini.",
        "A calibration override is active: processing uses the overridden values, not this file alone."
    ),
    NoViewFolder => (
        "Belum ada folder. Pilih folder untuk melihat isinya.",
        "No folder yet. Browse to a folder to view it."
    ),
    ReadingCalibration => ("Membaca kalibrasi...", "Reading the calibration..."),
    NoProfile => (
        "Tidak ada berkas .profile di folder ini.",
        "There is no .profile file in this folder."
    ),
    NoCamera => (
        "Tidak ada berkas .camera di folder ini.",
        "There is no .camera file in this folder."
    ),
    AmbiguousProfile => (
        "Ambigu: ada lebih dari satu .profile, pemrosesan akan menolak folder ini.",
        "Ambiguous: there is more than one .profile, processing refuses this folder."
    ),
    AmbiguousCamera => (
        "Ambigu: ada lebih dari satu .camera, pemrosesan akan menolak folder ini.",
        "Ambiguous: there is more than one .camera, processing refuses this folder."
    ),
    ManyCameras => (
        "Berkas ini memuat bukan tepat satu kamera: pemrosesan akan menolaknya.",
        "This file does not hold exactly one camera: processing refuses it."
    ),
    UsedByPipeline => ("dipakai pemrosesan", "used by processing"),
    SetGlobal => (
        "Set yang dipakai: global (satu pemasangan untuk semua beam)",
        "Set in use: global (one mounting for all beams)"
    ),
    SetPerBeam => ("Set yang dipakai: per beam", "Set in use: per beam"),
    GlobalMounting => ("Pemasangan global", "Global mounting"),
    PerBeamMounting => ("Pemasangan per beam", "Per-beam mounting"),
    Beam => ("Beam", "Beam"),
    Boresight => ("Boresight roll, pitch, heading (derajat)", "Boresight roll, pitch, heading (degrees)"),
    LeverArm => ("Lever arm x, y, z (m)", "Lever arm x, y, z (m)"),
    RollDeg => ("Roll (°)", "Roll (°)"),
    PitchDeg => ("Pitch (°)", "Pitch (°)"),
    HeadingDeg => ("Heading (°)", "Heading (°)"),
    XMetres => ("X (m)", "X (m)"),
    YMetres => ("Y (m)", "Y (m)"),
    ZMetres => ("Z (m)", "Z (m)"),
    ImageSize => ("Ukuran citra (piksel)", "Image size (pixels)"),
    FocalLength => ("Panjang fokus f", "Focal length f"),
    PrincipalPoint => ("Titik utama px, py", "Principal point px, py"),
    SkewAffinity => ("Skew s, afinitas a", "Skew s, affinity a"),
    Radial => ("Distorsi radial k1, k2, k3", "Radial distortion k1, k2, k3"),
    Tangential => ("Distorsi tangensial t1, t2", "Tangential distortion t1, t2"),
    TimeOffset => (
        "Time offset (seperti di berkas, tidak dipakai pemrosesan)",
        "Time offset (as in the file, not used by processing)"
    ),
    ReadingProject => ("Membaca proyek...", "Reading the project..."),
    ProjectUnreadable => ("Proyek tidak bisa dibaca.", "The project cannot be read."),
    Close => ("Tutup", "Close"),
    LeaveUnsaved => ("Tutup tanpa menyimpan", "Close without saving"),
    SettingsFor => ("Pengaturan untuk", "Settings for"),
    WholeProject => ("Seluruh proyek", "Whole project"),
    UsesProject => (
        "Penerbangan ini memakai pengaturan proyek.",
        "This flight uses the project's settings."
    ),
    NoteBaseOff => (
        "Base station hanya dipakai untuk trajektori sendiri (halaman Sumber trajektori).",
        "The base station is only used for an own trajectory (Trajectory source page)."
    ),
    ResultGone => (
        "Folder atau berkas hasil tidak ada lagi: sudah dipindah, diganti nama, atau dihapus.",
        "The result folder or file is gone: it was moved, renamed or deleted."
    ),
    OutputFolder => ("Folder keluaran (jalur lengkap)", "Output folder (full path)"),
    Import => ("Tambah penerbangan", "Add flights"),
    FlightFolders => (
        "Folder penerbangan, satu jalur lengkap per baris",
        "Flight folders, one full path per line"
    ),
    DropHint => (
        "Folder juga bisa diseret ke jendela ini.",
        "Folders can also be dragged onto this window."
    ),
    Add => ("Tambah", "Add"),
    Flights => ("Penerbangan", "Flights"),
    NoFlights => ("Belum ada penerbangan.", "No flights yet."),
    ProcessAll => ("Proses semua", "Process all"),
    KeepFlight => ("Biarkan di daftar", "Keep in the list"),
    StateNotStarted => ("belum dimulai", "not started"),
    StateRunning => ("sedang diproses", "running"),
    StateDone => ("selesai", "done"),
    StateFailed => ("gagal", "failed"),
    StateCancelled => ("dibatalkan", "cancelled"),
    StateInterrupted => ("terputus, jalankan lagi", "interrupted, run again"),
    Processing => ("Memproses", "Processing"),
    Working => ("Sedang bekerja", "Working"),
    Cancel => ("Batalkan", "Cancel"),
    Cancelling => ("Membatalkan...", "Cancelling..."),
    ConfirmClose => (
        "Pemrosesan masih berjalan. Hentikan dan tutup aplikasi?",
        "Processing is still running. Stop it and close the application?"
    ),
    StopAndClose => ("Hentikan dan tutup", "Stop and close"),
    KeepRunning => ("Lanjutkan pemrosesan", "Keep processing"),
    Dismiss => ("Tutup pesan", "Dismiss"),
    SettingsError => ("Pengaturan tidak bisa dibaca atau disimpan", "Cannot read or save settings"),
    ProjectError => ("Proyek tidak bisa dibuat, dibuka, atau disimpan", "Cannot create, open, or save the project"),
    ImportError => ("Folder tidak ditambahkan", "Folders not added"),
    PathError => ("Isi jalur lengkap", "Enter a full path"),
    NoPipeline => ("Program pemroses tidak ditemukan", "Processing program not found"),
    NothingToDo => (
        "Tidak ada penerbangan yang bisa diproses.",
        "There is no flight to process."
    ),
    Failure => ("Pemrosesan gagal. Rincian:", "Processing failed. Details:"),
    Trajectory => ("Trajektori", "Trajectory"),
    Calibration => ("Kalibrasi", "Calibration"),
    Strips => ("Strip adjustment", "Strip adjustment"),
    PagePayload => ("Sumber trajektori", "Trajectory source"),
    PageBase => ("Base station", "Base station"),
    PageSummary => ("Ringkasan", "Summary"),
    PageGeneral => ("Umum", "General"),
    PageLidar => ("LiDAR", "LiDAR"),
    PageCamera => ("Kamera", "Camera"),
    SourceEkf => ("EKF real-time dari berkas .sbg", "Real-time EKF from the .sbg file"),
    SourceOwn => (
        "Trajektori sendiri (PPK dengan base station, lalu INS)",
        "Own trajectory (PPK with a base station, then INS)"
    ),
    NoteSource => (
        "EKF adalah posisi yang dihitung alat saat terbang: hanya untuk melihat cepat, bukan untuk pekerjaan survei (terukur sekitar 1,7 m RMSE tinggi). Untuk survei pakai trajektori sendiri, yang butuh data base station.",
        "The EKF is the position the unit computed in flight: for a quick look only, not for survey work (measured about 1.7 m height RMSE). For survey work use an own trajectory, which needs base station data."
    ),
    NoteCoordinate => (
        "Derajat desimal (-7.5 atau 7.5 S) atau derajat menit detik (7 30 15.2 S). Huruf N/S/E/W atau U/S/T/B; desimal memakai titik.",
        "Decimal degrees (-7.5 or 7.5 S) or degrees minutes seconds (7 30 15.2 S). Letters N/S/E/W or U/S/T/B; use a decimal point."
    ),
    HeightEllipsoid => ("Tinggi elipsoid", "Ellipsoid height"),
    HeightOrthometric => ("Tinggi ortometrik", "Orthometric height"),
    NoteHeight => (
        "Elipsoid adalah tinggi dari GNSS; ortometrik adalah tinggi dari muka laut rata-rata (geoid).",
        "Ellipsoid height is what GNSS gives; orthometric height is measured from mean sea level (the geoid)."
    ),
    GeoidSbg => ("Ambil geoid N dari berkas .sbg", "Take the geoid N from the .sbg file"),
    GeoidTyped => ("Ketik geoid N", "Type the geoid N"),
    NoteGeoid => (
        "Geoid N adalah selisih tinggi elipsoid dikurangi tinggi ortometrik di lokasi itu.",
        "The geoid N is ellipsoid height minus orthometric height at that place."
    ),
    AntennaHeader => ("Tinggi antena dari header RINEX", "Antenna height from the RINEX header"),
    AntennaTyped => ("Ketik tinggi antena", "Type the antenna height"),
    NoteAntenna => (
        "Jarak tegak dari titik base di tanah ke antena; isi 0 bila koordinat base sudah di antena.",
        "Vertical distance from the ground mark to the antenna; type 0 if the base position is already at the antenna."
    ),
    NoteBaseObs => (
        "Kosongkan untuk memakai satu-satunya berkas observasi RINEX di folder penerbangan.",
        "Leave empty to use the only RINEX observation file in the flight folder."
    ),
    SnrDefault => ("SNR mask bawaan", "Default SNR mask"),
    SnrTyped => ("Ketik SNR mask", "Type an SNR mask"),
    SnrOff => ("Tanpa SNR mask", "No SNR mask"),
    NoteSnr => (
        "SNR mask membuang sinyal satelit yang lemah, misalnya akibat pepohonan.",
        "The SNR mask drops weak satellite signals, for example under trees."
    ),
    NoteCalib => (
        "Bawaan memakai berkas kalibrasi di folder penerbangan. Folder sendiri harus berisi satu berkas .profile LiDAR.",
        "By default the calibration files of the flight folder are used. Your own folder must hold one LiDAR .profile file."
    ),
    OverrideNone => ("Tanpa penimpaan", "No overrides"),
    OverrideFile => ("Berkas penimpaan YAML", "Override YAML file"),
    OverrideTyped => ("Ketik nilai (halaman LiDAR dan Kamera)", "Typed values (LiDAR and Camera pages)"),
    NoteTypedOff => (
        "Untuk mengisi nilai di sini, pilih \"Ketik nilai\" di halaman Kalibrasi.",
        "To type values here, choose \"Typed values\" on the Calibration page."
    ),
    NoteLidar => (
        "Boresight adalah sudut pemasangan sensor; lever arm adalah jarak sensor dari acuan IMU. Nilai LiDAR yang diketik berlaku sebagai satu pemasangan untuk semua beam. Isi keenam angka atau kosongkan semua.",
        "Boresight is the mounting angle of the sensor; the lever arm is its offset from the IMU reference. Typed LiDAR values are one mounting for all beams. Fill all six numbers or none."
    ),
    NoteCamera => (
        "Dipakai hanya bila sumber warna adalah foto udara (lihat Pewarnaan). Kosongkan yang tidak diubah. Nilai time-offset di berkas kamera tidak dipakai: waktu foto diatur dengan latensi foto di Pewarnaan.",
        "Used only when the colour comes from the aerial photos (see Colouring). Leave empty what you do not change. The time-offset of the camera file is not used: set the photo time with the photo latency under Colouring."
    ),
    AdjustOn => ("Jalankan strip adjustment", "Run the strip adjustment"),
    NoteAdjust => (
        "Menyamakan tinggi antar jalur terbang yang bertumpang dan mengoreksi boresight sensor; waktu proses sekitar dua kali lebih lama.",
        "Matches the heights of overlapping flight lines and also corrects the sensor boresight; processing takes about twice as long."
    ),
    NoteGcp => (
        "GCP adalah titik kontrol di tanah. Baris pertama berkas harus persis \"ID X Y Z\", lalu satu titik per baris: ID, easting, northing UTM, tinggi elipsoid. Tanpa strip adjustment, GCP hanya memeriksa point cloud. Dengan adjustment, GCP juga menggeser tingginya, sehingga RMSE bukan lagi uji akurasi yang independen.",
        "A GCP is a surveyed ground point. The first line of the file must be exactly \"ID X Y Z\", then one point per line: ID, UTM easting, northing, ellipsoid height. Without strip adjustment the GCPs only check the cloud. With it they also shift its height, so the RMSE is then no independent accuracy check."
    ),
    NoteScan => (
        "Hanya titik dengan sudut pindai sampai batas ini yang ditulis. Kosongkan untuk semua.",
        "Only points within this scan angle are written. Leave empty for all."
    ),
    CheckingFiles => ("Memeriksa berkas...", "Checking files..."),
    ReportCut => (
        "(Sebagian baris di tengah laporan dipotong.)",
        "(Some lines in the middle of the report were cut.)"
    ),
    Outdated => (
        "Pengaturan sudah berubah sejak hasil ini dibuat.",
        "The settings changed since this result was made."
    ),
    SettingsIncomplete => ("Lengkapi pengaturan dulu", "Complete the settings first"),
    SettingsComplete => ("Pengaturan lengkap.", "The settings are complete."),
    StepTrajectory => ("Langkah: menghitung trajektori", "Step: computing the trajectory"),
    StepCloud => ("Langkah: membuat point cloud", "Step: making the point cloud"),
    Leftovers => (
        "Ada folder yang belum selesai dari proses sebelumnya di folder keluaran. RUSTATION tidak menghapusnya; periksa lalu hapus sendiri bila tidak dipakai.",
        "The output folder holds unfinished folders of earlier runs. RUSTATION does not delete them; check them and delete them yourself if not needed."
    ),
    View3d => ("Tampilan 3D", "3D view"),
    ViewTop => ("Tampak atas", "Top view"),
    ViewPerspective => ("Perspektif", "Perspective"),
    ViewFit => ("Paskan", "Fit"),
    ColorHeight => ("Tinggi", "Height"),
    ColorIntensity => ("Intensitas", "Intensity"),
    ColorLine => ("Jalur terbang", "Flight line"),
    ColorReturn => ("Nomor return", "Return number"),
    ColorRgb => ("RGB", "RGB"),
    PointTwoPx => ("2 px", "2 px"),
    PointOnePx => ("1 px", "1 px"),
    PointsShown => ("Titik tampil / total", "Points shown / total"),
    ViewerEmpty => (
        "Pilih penerbangan yang sudah selesai untuk melihat point cloud.",
        "Select a finished flight to see its point cloud."
    ),
    ViewerNoPoints => ("Berkas tidak berisi titik.", "The file has no points."),
    ViewerLoading => ("Memuat point cloud", "Loading point cloud"),
    ViewerError => ("Point cloud tidak bisa dibuka", "Cannot open the point cloud"),
    ViewerStopped => ("Pemuatan berhenti tak terduga.", "Loading stopped unexpectedly."),
    Timeline => ("Timeline jalur", "Line timeline"),
    ShowAll => ("Tampilkan semua", "Show all"),
    HeightCleared => (
        "Tinggi dikosongkan: posisi yang ditempel tidak memuat tinggi.",
        "Height emptied: the pasted position has none."
    ),
    Back => ("Kembali", "Back"),
    Next => ("Lanjut", "Next"),
    PageOptions => ("Payload / opsi PPK", "Payload / PPK options"),
    SourceFile => (
        "Berkas SBET (trajektori yang sudah jadi)",
        "SBET file (a finished trajectory)"
    ),
    NoteSbet => (
        "Berkas SBET (.sbet atau .out) milik penerbangan ini, misalnya dari CloudStation atau POSPac. Berkas harus mencakup paling sedikit separuh penerbangan.",
        "An SBET file (.sbet or .out) of this flight, for example from CloudStation or POSPac. It must cover at least half of the flight."
    ),
    NoteOwnOnly => (
        "Halaman ini hanya berlaku untuk trajektori sendiri (halaman Sumber trajektori).",
        "This page only applies to an own trajectory (Trajectory source page)."
    ),
    FilterSbet => ("Berkas SBET", "SBET file"),
    UseThisFile => ("Pakai berkas ini", "Use this file"),
    NoBaseHeader => (
        "Berkas observasi base tidak bisa dibaca.",
        "The base observation file cannot be read."
    ),
    NoAntennaHeader => (
        "Header tidak memuat tinggi antena: pilih \"Ketik tinggi antena\".",
        "The header holds no antenna height: choose \"Type the antenna height\"."
    ),
    AntennaUsed => ("dipakai pemrosesan", "used by processing"),
    AntennaNotUsed => (
        "tidak dipakai: tinggi antena diketik",
        "not used: the antenna height is typed"
    ),
    SpanCovers => (
        "Observasi base mencakup seluruh penerbangan.",
        "The base observations cover the whole flight."
    ),
    SpanShort => (
        "Peringatan: observasi base tidak mencakup seluruh penerbangan.",
        "Warning: the base observations do not cover the whole flight."
    ),
    SpanUnknown => (
        "Rentang waktu observasi base tidak diperiksa.",
        "The time span of the base observations was not checked."
    ),
    HeaderNotChecked => (
        "Posisi tidak dibandingkan dengan header RINEX (header tanpa posisi, atau lintang dan bujur belum diisi).",
        "The position was not compared with the RINEX header (no position in the header, or latitude and longitude not typed yet)."
    ),
    HeaderSame => (
        "Peringatan: posisi sama persis dengan posisi di header RINEX, yang biasanya hanya perkiraan. Pakai koordinat hasil pengukuran titik base.",
        "Warning: the position is exactly the one in the RINEX header, which is usually only approximate. Use the surveyed coordinates of the base point."
    ),
    DatumNone => ("Tidak disebutkan", "Not stated"),
    NoteDatum => (
        "Hanya keterangan: koordinat dipakai seperti diketik, tanpa transformasi, dan point cloud mewarisi datum itu.",
        "Information only: the coordinates are used as typed, nothing is transformed, and the point cloud inherits that datum."
    ),
    RtklibFound => ("Alat RTKLIB ditemukan.", "The RTKLIB tools were found."),
    RtklibMissing => (
        "Alat RTKLIB tidak ditemukan: isi folder RTKLIB di Pengaturan.",
        "The RTKLIB tools were not found: set the RTKLIB folder under Settings."
    ),
    OpenReport => ("Buka laporan trajektori", "Open trajectory report"),
    OpenError => ("Tidak bisa membuka berkas", "Cannot open the file"),
    Export => ("Ekspor LAS/LAZ", "Export LAS/LAZ"),
    NoteExport => (
        "Hasil penerbangan yang selesai disalin ke folder pilihan sebagai LAS atau LAZ. Hasil asli tidak diubah. LAS beberapa kali lebih besar daripada LAZ.",
        "The results of finished flights are written into the chosen folder as LAS or LAZ. The originals are not changed. LAS is several times larger than LAZ."
    ),
    ExportFlights => ("Penerbangan yang diekspor", "Flights to export"),
    NothingToExport => (
        "Belum ada hasil yang bisa diekspor.",
        "There is no result to export yet."
    ),
    ExportFormat => ("Format", "Format"),
    FormatLas => ("LAS (tanpa kompresi)", "LAS (not compressed)"),
    FormatLaz => ("LAZ (terkompresi)", "LAZ (compressed)"),
    TargetFolder => ("Folder tujuan (jalur lengkap)", "Target folder (full path)"),
    Overwrite => ("Timpa berkas yang sudah ada", "Overwrite existing files"),
    ExportStart => ("Ekspor", "Export"),
    Exporting => ("Mengekspor", "Exporting"),
    ConfirmCloseExport => (
        "Ekspor masih berjalan. Hentikan dan tutup aplikasi?",
        "The export is still running. Stop it and close the application?"
    ),
    KeepExporting => ("Lanjutkan ekspor", "Keep exporting"),
}

pub fn flight_count(lang: Lang, n: usize) -> String {
    if n == 0 {
        return lang
            .pick("Belum ada penerbangan", "No flights yet")
            .to_owned();
    }
    let en = if n == 1 { "flight" } else { "flights" };
    format!("{n} {}", lang.pick("penerbangan", en))
}

pub fn segment_counts(lang: Lang, lines: usize, turns: usize, transits: usize) -> String {
    let count = |n: usize, id: &str, one: &str, many: &str| {
        format!("{n} {}", lang.pick(id, if n == 1 { one } else { many }))
    };
    [
        count(lines, "jalur", "survey line", "survey lines"),
        count(turns, "belokan", "turn", "turns"),
        count(transits, "transit", "transit", "transits"),
    ]
    .join(", ")
}

pub fn segment_name(lang: Lang, kind: SegmentKind, line: Option<u16>) -> String {
    let name = match kind {
        SegmentKind::Survey => lang.pick("Jalur", "Survey line"),
        SegmentKind::Turn => lang.pick("Belokan", "Turn"),
        SegmentKind::Transit => "Transit",
    };
    match line {
        Some(line) => format!("{name} {line}"),
        None => name.to_owned(),
    }
}

/// Minutes and seconds.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Tooltip and screen reader name of a segment; `start` counts from the first point.
pub fn segment_detail(lang: Lang, name: &str, start: f64, duration: f64, points: usize) -> String {
    let en = if points == 1 { "point" } else { "points" };
    format!(
        "{name}, {} {}, {} {}, {points} {}",
        lang.pick("mulai", "start"),
        clock(start),
        lang.pick("durasi", "duration"),
        clock(duration),
        lang.pick("titik", en)
    )
}

pub fn showing(lang: Lang, detail: &str) -> String {
    format!("{}: {detail}", lang.pick("Ditampilkan", "Showing"))
}

pub fn open_named(lang: Lang, name: &str) -> String {
    format!("{}: {name}", lang.pick("Buka", "Open"))
}

pub fn saved_projects(lang: Lang, n: usize) -> String {
    let en = if n == 1 { "project" } else { "projects" };
    format!(
        "{n} {}",
        lang.pick("proyek tersimpan", &format!("saved {en}"))
    )
}

pub fn remove_recent(lang: Lang) -> &'static str {
    lang.pick(
        "Hapus dari daftar (folder tidak dihapus)",
        "Remove from list (folder is not deleted)",
    )
}

pub fn menu_of(lang: Lang, name: &str) -> String {
    format!("{}: {name}", lang.pick("Menu", "Menu"))
}

/// "Changed 2026-12-22 08:15 UTC". Local time would need a new dependency, so it says UTC.
pub fn changed(lang: Lang, at: SystemTime) -> String {
    format!("{} {}", lang.pick("Diubah", "Changed"), utc(at))
}

/// Date and time in the proleptic Gregorian calendar (H. Hinnant, `civil_from_days`). A time
/// before 1970 is shown as 1970.
fn utc(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // days since 0000-03-01
    let z = days + 719_468;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = z / 146_097 * 400 + yoe + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 3600,
        rest / 60 % 60
    )
}

/// "2026-12-22 08:15", or "-" when unknown.
pub fn flight_time(date: Option<Stamp>) -> String {
    date.map_or_else(
        || "-".to_owned(),
        |d| {
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                d.year, d.month, d.day, d.hour, d.minute
            )
        },
    )
}

pub fn size(bytes: u64) -> String {
    let (unit, name) = if bytes >= 1_000_000_000 {
        (1e9, "GB")
    } else {
        (1e6, "MB")
    };
    format!("{:.1} {name}", bytes as f64 / unit)
}

pub fn checked_flights(lang: Lang, n: usize) -> String {
    match lang {
        Lang::Id => format!("{n} penerbangan dicentang"),
        Lang::En if n == 1 => "1 flight checked".to_owned(),
        Lang::En => format!("{n} flights checked"),
    }
}

pub fn scan_capped(lang: Lang, n: usize) -> String {
    match lang {
        Lang::Id => format!(
            "Pemindaian berhenti setelah {n} folder: daftar mungkin tidak lengkap. Pilih folder data yang lebih sempit."
        ),
        Lang::En => format!(
            "The scan stopped after {n} folders: the list may be incomplete. Choose narrower data folders."
        ),
    }
}

pub fn remove_data_folder(lang: Lang, path: &str) -> String {
    format!("{}: {path}", Text::RemoveFromList.get(lang))
}

pub fn calibration_of(lang: Lang, flight: &str) -> String {
    format!(
        "{} {flight}",
        lang.pick("Folder untuk penerbangan", "Folder for flight")
    )
}

pub fn camera_number(lang: Lang, i: usize) -> String {
    format!("{} {i}", Text::PageCamera.get(lang))
}

/// An error of reading a calibration; `detail` holds key paths, never values or file names.
pub fn calibration_error(lang: Lang, detail: &str) -> String {
    format!(
        "{}: {detail}",
        lang.pick("Tidak bisa dibaca", "Cannot be read")
    )
}

/// `text` with its middle replaced by an ellipsis so that `keep` characters of it remain.
pub fn elide_middle(text: &str, keep: usize) -> String {
    let n = text.chars().count();
    if n <= keep {
        return text.to_owned();
    }
    let head: String = text.chars().take(keep / 2).collect();
    let tail: String = text.chars().skip(n - (keep - keep / 2)).collect();
    format!("{head}\u{2026}{tail}")
}

pub fn flight_of(lang: Lang, i: usize, n: usize) -> String {
    format!(
        "{} {i} {} {n}",
        lang.pick("Penerbangan", "Flight"),
        lang.pick("dari", "of")
    )
}

pub fn elapsed(lang: Lang, seconds: u64) -> String {
    format!(
        "{}: {:02}:{:02}:{:02}",
        lang.pick("Waktu berjalan", "Elapsed time"),
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

pub fn process_again(lang: Lang, name: &str) -> String {
    format!("{}: {name}", lang.pick("Proses lagi", "Process again"))
}

pub fn result_of(lang: Lang, name: &str) -> String {
    format!("{}: {name}", lang.pick("Hasil", "Result"))
}

pub fn remove_flight(lang: Lang, name: &str) -> String {
    format!(
        "{}: {name}",
        lang.pick("Hapus dari daftar", "Remove from list")
    )
}

pub fn confirm_remove(lang: Lang, name: &str) -> String {
    match lang {
        Lang::Id => format!("Hapus {name} dari daftar? Berkas di disk tidak dihapus."),
        Lang::En => format!("Remove {name} from the list? No file on disk is deleted."),
    }
}

pub fn own_trajectory(lang: Lang, name: &str) -> String {
    format!(
        "{} {name}",
        lang.pick(
            "Pengaturan trajektori sendiri untuk",
            "Own trajectory settings for"
        )
    )
}

pub fn own_calibration(lang: Lang, name: &str) -> String {
    format!(
        "{} {name}",
        lang.pick(
            "Pengaturan kalibrasi sendiri untuk",
            "Own calibration settings for"
        )
    )
}

pub fn own_colour(lang: Lang, name: &str) -> String {
    format!(
        "{} {name}",
        lang.pick(
            "Pengaturan pewarnaan sendiri untuk",
            "Own colouring settings for"
        )
    )
}

pub fn read_as(lang: Lang, degrees: f64) -> String {
    format!("{}: {degrees:.7}°", lang.pick("Dibaca sebagai", "Read as"))
}

pub fn not_deleted(lang: Lang, path: &str) -> String {
    format!(
        "{} {path}",
        lang.pick(
            "Folder yang belum selesai tidak bisa dihapus dan dapat memuat posisi base. Hapus sendiri:",
            "An unfinished folder could not be deleted and may hold the base position. Delete it yourself:"
        )
    )
}

pub fn earlier_result(lang: Lang, name: &str) -> String {
    format!(
        "{} {name}",
        lang.pick(
            "Hasil di bawah dari proses sebelumnya yang selesai, di folder",
            "The result below is from the earlier finished run, in folder"
        )
    )
}

pub fn result_kept(lang: Lang, path: &str) -> String {
    format!(
        "{} {path}",
        lang.pick(
            "Hasil lengkap tetapi folder tidak bisa diganti nama. Hasil ada di",
            "The result is complete but its folder could not be renamed. It is in"
        )
    )
}

pub fn field_label(lang: Lang, field: Field) -> &'static str {
    use Field::*;
    let (id, en) = match field {
        Source => ("Sumber trajektori", "Trajectory source"),
        Lat => ("Lintang base (latitude)", "Base latitude"),
        Lon => ("Bujur base (longitude)", "Base longitude"),
        Height => ("Tinggi base (meter)", "Base height (metres)"),
        HeightType => ("Jenis tinggi", "Height type"),
        Geoid => ("Sumber geoid N", "Geoid N source"),
        GeoidN => ("Geoid N (meter)", "Geoid N (metres)"),
        Antenna => ("Sumber tinggi antena", "Antenna height source"),
        AntennaH => ("Tinggi antena (meter)", "Antenna height (metres)"),
        BaseObs => (
            "Berkas observasi base (jalur lengkap, opsional)",
            "Base observation file (full path, optional)",
        ),
        Snr => ("SNR mask", "SNR mask"),
        SnrValue => ("SNR mask (dB-Hz)", "SNR mask (dB-Hz)"),
        SbetFile => ("Berkas SBET (jalur lengkap)", "SBET file (full path)"),
        Datum => ("Datum koordinat base", "Datum of the base position"),
        CalibFolder => (
            "Folder kalibrasi LiDAR sendiri (jalur lengkap, opsional)",
            "Own LiDAR calibration folder (full path, optional)",
        ),
        Override => ("Penimpaan nilai kalibrasi", "Calibration overrides"),
        OverrideFile => (
            "Berkas penimpaan (jalur lengkap)",
            "Override file (full path)",
        ),
        LidarBoresightX => ("Boresight LiDAR X (derajat)", "LiDAR boresight X (degrees)"),
        LidarBoresightY => ("Boresight LiDAR Y (derajat)", "LiDAR boresight Y (degrees)"),
        LidarBoresightZ => ("Boresight LiDAR Z (derajat)", "LiDAR boresight Z (degrees)"),
        LidarLeverX => ("Lever arm LiDAR X (meter)", "LiDAR lever arm X (metres)"),
        LidarLeverY => ("Lever arm LiDAR Y (meter)", "LiDAR lever arm Y (metres)"),
        LidarLeverZ => ("Lever arm LiDAR Z (meter)", "LiDAR lever arm Z (metres)"),
        // never shown
        CameraIndex => return field.key(),
        CameraBoresightX => (
            "Boresight kamera X (derajat)",
            "Camera boresight X (degrees)",
        ),
        CameraBoresightY => (
            "Boresight kamera Y (derajat)",
            "Camera boresight Y (degrees)",
        ),
        CameraBoresightZ => (
            "Boresight kamera Z (derajat)",
            "Camera boresight Z (degrees)",
        ),
        CameraLeverX => ("Lever arm kamera X (meter)", "Camera lever arm X (metres)"),
        CameraLeverY => ("Lever arm kamera Y (meter)", "Camera lever arm Y (metres)"),
        CameraLeverZ => ("Lever arm kamera Z (meter)", "Camera lever arm Z (metres)"),
        CameraF => ("Intrinsik f", "Intrinsic f"),
        CameraPx => ("Intrinsik px", "Intrinsic px"),
        CameraPy => ("Intrinsik py", "Intrinsic py"),
        CameraS => ("Intrinsik s", "Intrinsic s"),
        CameraA => ("Intrinsik a", "Intrinsic a"),
        CameraK1 => ("Distorsi k1", "Distortion k1"),
        CameraK2 => ("Distorsi k2", "Distortion k2"),
        CameraK3 => ("Distorsi k3", "Distortion k3"),
        CameraT1 => ("Distorsi t1", "Distortion t1"),
        CameraT2 => ("Distorsi t2", "Distortion t2"),
        Gcp => (
            "Berkas GCP (jalur lengkap, opsional)",
            "GCP file (full path, optional)",
        ),
        Adjust => ("Strip adjustment", "Strip adjustment"),
        ScanAngle => (
            "Batas sudut pindai (derajat, opsional)",
            "Scan angle limit (degrees, optional)",
        ),
        ColorSource => ("Sumber warna point cloud", "Source of the point colour"),
        PhotoFolder => (
            "Folder foto udara (jalur lengkap, opsional)",
            "Aerial photo folder (full path, optional)",
        ),
        CameraFolder => (
            "Folder kalibrasi kamera (jalur lengkap, opsional)",
            "Camera calibration folder (full path, optional)",
        ),
        PhotoLatency => (
            "Latensi foto (detik, opsional)",
            "Photo latency (seconds, optional)",
        ),
        OrthoFile => (
            "Berkas ortomosaik GeoTIFF (jalur lengkap)",
            "Orthomosaic GeoTIFF file (full path)",
        ),
    };
    match lang {
        Lang::Id => id,
        Lang::En => en,
    }
}

pub fn problem(lang: Lang, problem: Problem) -> String {
    let text = match problem {
        Problem::Required => ("wajib diisi", "is required"),
        Problem::NotNumber => (
            "bukan angka (desimal memakai titik)",
            "is not a number (use a decimal point)",
        ),
        Problem::NotCoordinate => (
            "tidak terbaca sebagai koordinat untuk kolom ini",
            "cannot be read as a coordinate for this field",
        ),
        Problem::Range(lo, hi) => {
            return match lang {
                Lang::Id => format!("harus antara {lo} dan {hi}"),
                Lang::En => format!("must be between {lo} and {hi}"),
            };
        }
        Problem::Above(limit) => {
            return match lang {
                Lang::Id => format!("harus lebih besar dari {limit}"),
                Lang::En => format!("must be greater than {limit}"),
            };
        }
        Problem::AllThree => (
            "isi ketiga angka (X, Y, Z) atau kosongkan semua",
            "fill all three numbers (X, Y, Z) or none",
        ),
        Problem::AllSix => (
            "isi keenam nilai LiDAR (boresight dan lever arm) atau kosongkan semua",
            "fill all six LiDAR values (boresight and lever arm) or none",
        ),
        Problem::Unreadable => (
            "tidak bisa dibaca (bukan teks, atau lebih dari 1 MiB)",
            "cannot be read (not a text file, or over 1 MiB)",
        ),
        Problem::Gcp(GcpError::BadHeader) => (
            "baris pertama harus persis: ID X Y Z",
            "the first line must be exactly: ID X Y Z",
        ),
        Problem::Gcp(GcpError::Empty) => ("tidak memuat satu pun GCP", "holds no GCP"),
        Problem::Gcp(GcpError::BadColumns { line }) => {
            return match lang {
                Lang::Id => format!("baris {line} harus berisi 4 kolom"),
                Lang::En => format!("line {line} needs 4 columns"),
            };
        }
        Problem::Gcp(GcpError::BadNumber { line }) => {
            return match lang {
                Lang::Id => format!("baris {line} memuat nilai yang bukan angka"),
                Lang::En => format!("line {line} holds a value that is not a number"),
            };
        }
        Problem::NothingTyped => (
            "belum ada nilai yang diketik",
            "no value has been typed yet",
        ),
        Problem::NotFullPath => ("bukan jalur lengkap", "is not a full path"),
        Problem::NotFile => ("berkas tidak ditemukan", "file not found"),
        Problem::NotFolder => ("folder tidak ditemukan", "folder not found"),
        Problem::NotTiff => (
            "harus berkas .tif atau .tiff",
            "must be a .tif or .tiff file",
        ),
        Problem::NotOneCamera => (
            "folder harus berisi tepat satu berkas .camera",
            "the folder must hold exactly one .camera file",
        ),
        Problem::NoJpg => (
            "folder tidak memuat satu pun berkas .jpg",
            "the folder holds no .jpg file",
        ),
        Problem::SharedPhotos => (
            "folder yang sama dipakai penerbangan lain, padahal foto milik satu penerbangan; nyalakan pengaturan pewarnaan sendiri untuk penerbangan ini dan isi folder fotonya di sana",
            "another flight uses the same folder, but photos belong to one flight; switch on this flight's own colouring settings and set its photo folder there",
        ),
        Problem::NoPhotos => (
            "penerbangan ini tidak punya folder EmbeddedCameraPhotos berisi berkas .jpg; nyalakan pengaturan pewarnaan sendiri untuk penerbangan ini dan isi folder fotonya di sana",
            "this flight has no EmbeddedCameraPhotos folder with .jpg files; switch on this flight's own colouring settings and set its photo folder there",
        ),
        Problem::NoCameraCalib => (
            "penerbangan ini tidak punya folder calibration/Camera berisi satu berkas .camera; isi folder kalibrasi kamera di Pewarnaan",
            "this flight has no calibration/Camera folder with one .camera file; set a camera calibration folder under Colouring",
        ),
        Problem::SbetUnreadable => (
            "tidak bisa dibaca sebagai SBET",
            "cannot be read as an SBET file",
        ),
        Problem::SbetNoCoverage => (
            "tidak mencakup waktu penerbangan ini sama sekali (berkas penerbangan lain?)",
            "covers none of this flight's time (the file of another flight?)",
        ),
        Problem::NoBaseObs => (
            "tidak ada berkas observasi RINEX di folder penerbangan; pilih berkasnya",
            "the flight folder has no RINEX observation file; choose one",
        ),
        Problem::ManyBaseObs => (
            "folder penerbangan memuat lebih dari satu berkas observasi RINEX; pilih salah satu",
            "the flight folder holds more than one RINEX observation file; choose one",
        ),
        Problem::LatSign(true) => (
            "seharusnya negatif (selatan) menurut header RINEX",
            "should be negative (south) according to the RINEX header",
        ),
        Problem::LatSign(false) => (
            "seharusnya positif (utara) menurut header RINEX",
            "should be positive (north) according to the RINEX header",
        ),
        Problem::LonSign(true) => (
            "seharusnya negatif (barat) menurut header RINEX",
            "should be negative (west) according to the RINEX header",
        ),
        Problem::LonSign(false) => (
            "seharusnya positif (timur) menurut header RINEX",
            "should be positive (east) according to the RINEX header",
        ),
    };
    lang.pick(text.0, text.1).to_owned()
}

/// "Latitude should be negative ...": the label and the problem read as one sentence for the sign
/// problems.
fn sentence(problem: Problem) -> bool {
    matches!(problem, Problem::LatSign(_) | Problem::LonSign(_))
}

/// A sign the header contradicts and the flight area does not confirm: not blocking.
pub fn sign_doubt(lang: Lang, field: Field, why: Problem) -> String {
    let what = field_problem(lang, field, why);
    match lang {
        Lang::Id => format!(
            "Peringatan: {what}, tetapi area terbang tidak membuktikannya. Periksa tandanya."
        ),
        Lang::En => {
            format!("Warning: {what}, but the flight area does not confirm it. Check the sign.")
        }
    }
}

pub fn far_from_header(lang: Lang, metres: f64) -> String {
    let km = metres / 1000.0;
    match lang {
        Lang::Id => format!("Peringatan: {km:.1} km dari posisi di header RINEX."),
        Lang::En => format!("Warning: {km:.1} km from the position in the RINEX header."),
    }
}

pub fn baseline(lang: Lang, metres: f64, long: bool) -> String {
    let km = metres / 1000.0;
    let note = if long {
        lang.pick(
            ": terlalu jauh untuk PPK yang baik (di atas 30 km)",
            ": too long for good PPK (above 30 km)",
        )
    } else {
        ""
    };
    format!(
        "{}: {km:.1} km{note}",
        lang.pick("Baseline ke area terbang", "Baseline to the flight area")
    )
}

pub fn coverage(lang: Lang, share: f64, low: bool) -> String {
    let percent = (share * 100.0).floor();
    let all = match lang {
        Lang::Id => format!("SBET mencakup {percent}% waktu penerbangan."),
        Lang::En => format!("The SBET covers {percent}% of the flight's time."),
    };
    if !low {
        return all;
    }
    let hint = lang.pick(
        "Periksa berkasnya: titik di luar waktu itu tidak ditulis.",
        "Check the file: points outside that time are not written.",
    );
    format!("{all} {hint}")
}

pub fn auto_base(lang: Lang, path: &str) -> String {
    format!(
        "{}: {path}",
        lang.pick("Akan dipakai otomatis", "Will be used automatically")
    )
}

pub fn antenna_header(lang: Lang, metres: f64, used: Text) -> String {
    format!(
        "{}: {metres:.4} m ({})",
        lang.pick("Tinggi antena di header", "Antenna height in the header"),
        used.get(lang)
    )
}

pub fn marker(lang: Lang, name: &str) -> String {
    format!(
        "{}: {name}",
        lang.pick("Nama stasiun (marker)", "Station name (marker)")
    )
}

pub fn export_done(lang: Lang, name: &str, bytes: u64) -> String {
    format!("{name}: {} ({})", lang.pick("selesai", "done"), size(bytes))
}

pub fn export_failed(lang: Lang, name: &str, why: &str) -> String {
    format!("{name}: {}: {why}", lang.pick("gagal", "failed"))
}

pub fn export_same(lang: Lang, name: &str) -> String {
    export_failed(
        lang,
        name,
        lang.pick(
            "folder tujuan adalah folder hasil itu sendiri; berkas sumber tidak ditimpa",
            "the target is the result itself; the source file is not overwritten",
        ),
    )
}

pub fn export_cancelled(lang: Lang, name: &str) -> String {
    format!("{name}: {}", Text::StateCancelled.get(lang))
}

/// "label: problem".
pub fn field_problem(lang: Lang, field: Field, why: Problem) -> String {
    // without the "(full path, optional)" kind of hint
    let label = field_label(lang, field);
    let label = label.split_once(" (").map_or(label, |(name, _)| name);
    let join = if sentence(why) { " " } else { ": " };
    format!("{label}{join}{}", problem(lang, why))
}

/// The application's own reasons translated; those of the system stay in English.
pub fn file_error(lang: Lang, e: &FileError) -> String {
    let reason = match &e.reason {
        Reason::NotFullPath => lang.pick("bukan jalur lengkap", "not a full path"),
        Reason::NotUnicode => lang.pick(
            "jalur bukan Unicode yang sah",
            "the path is not valid Unicode",
        ),
        Reason::ProjectExists => lang.pick(
            "sudah ada proyek di folder ini",
            "a project already exists here",
        ),
        Reason::ProjectVersion => lang.pick(
            "versi berkas proyek tidak didukung",
            "unsupported project file version",
        ),
        Reason::BadKey(key) => {
            return format!(
                "{}: {key}: {}",
                e.path.display(),
                lang.pick("tidak ada atau jenisnya salah", "missing or wrong type")
            );
        }
        Reason::NotStorable => lang.pick(
            "tidak disimpan: ada teks yang tidak bisa disimpan atau berkas terlalu besar",
            "not saved: a text cannot be stored or the file is too large",
        ),
        Reason::Other(other) => other,
    };
    format!("{}: {reason}", e.path.display())
}

pub fn status(lang: Lang, state: Text) -> String {
    format!("Status: {}", state.get(lang))
}

pub fn file_missing(lang: Lang, kind: &str) -> String {
    format!(
        "{} .{kind} {}",
        lang.pick("Masalah: berkas", "Problem: the"),
        lang.pick("tidak ada", "file is missing")
    )
}

pub fn file_multiple(lang: Lang, kind: &str) -> String {
    format!(
        "{} .{kind}{}",
        lang.pick(
            "Masalah: ada lebih dari satu berkas",
            "Problem: more than one"
        ),
        lang.pick("", " file")
    )
}

pub fn folder_unreadable(lang: Lang) -> String {
    lang.pick(
        "Masalah: folder tidak bisa dibaca",
        "Problem: the folder cannot be read",
    )
    .to_owned()
}

pub fn duplicate(lang: Lang, path: &str) -> String {
    format!(
        "{path}: {}",
        lang.pick("sudah ada di daftar", "already in the list")
    )
}

pub fn not_a_folder(lang: Lang, path: &str) -> String {
    format!("{path}: {}", lang.pick("bukan folder", "not a folder"))
}

pub fn not_full_path(lang: Lang, path: &str) -> String {
    format!(
        "{path}: {}",
        lang.pick("bukan jalur lengkap", "not a full path")
    )
}

pub fn not_unicode(lang: Lang, path: &str) -> String {
    format!(
        "{path}: {}",
        lang.pick("nama bukan Unicode yang sah", "name is not valid Unicode")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_has_both_languages() {
        for t in Text::ALL {
            for lang in [Lang::Id, Lang::En] {
                assert!(!t.get(lang).trim().is_empty(), "{t:?} {lang:?}");
                assert_eq!(Lang::from_code(lang.code()), Some(lang));
            }
        }
        for lang in [Lang::Id, Lang::En] {
            for s in [
                flight_of(lang, 1, 2),
                elapsed(lang, 3725),
                status(lang, Text::StateDone),
                file_missing(lang, "ys"),
                file_multiple(lang, "ys"),
                folder_unreadable(lang),
                duplicate(lang, "p"),
                not_a_folder(lang, "p"),
                not_full_path(lang, "p"),
                not_unicode(lang, "p"),
                process_again(lang, "p"),
                result_of(lang, "p"),
                remove_flight(lang, "p"),
                confirm_remove(lang, "p"),
                own_trajectory(lang, "p"),
                own_calibration(lang, "p"),
                own_colour(lang, "p"),
                problem(lang, Problem::NotTiff),
                problem(lang, Problem::NotOneCamera),
                problem(lang, Problem::NoPhotos),
                problem(lang, Problem::NoJpg),
                problem(lang, Problem::SharedPhotos),
                problem(lang, Problem::Above(0.0)),
                problem(lang, Problem::NoCameraCalib),
                read_as(lang, 1.5),
                result_kept(lang, "p"),
                not_deleted(lang, "p"),
                earlier_result(lang, "p"),
                flight_count(lang, 1),
                open_named(lang, "p"),
                remove_recent(lang).to_owned(),
                menu_of(lang, "p"),
                saved_projects(lang, 1),
                flight_count(lang, 0),
                changed(lang, UNIX_EPOCH),
                segment_counts(lang, 1, 2, 0),
                segment_name(lang, SegmentKind::Turn, None),
                segment_detail(lang, "p", 1.0, 2.0, 3),
                showing(lang, "p"),
                problem(lang, Problem::AllSix),
                problem(lang, Problem::Gcp(GcpError::BadColumns { line: 2 })),
                problem(lang, Problem::Range(0.0, 1.0)),
                flight_time(None),
                size(0),
                checked_flights(lang, 1),
                scan_capped(lang, 2),
                remove_data_folder(lang, "p"),
                calibration_of(lang, "p"),
                camera_number(lang, 0),
                calibration_error(lang, "p"),
                far_from_header(lang, 2000.0),
                baseline(lang, 40_000.0, true),
                coverage(lang, 0.4, true),
                auto_base(lang, "p"),
                antenna_header(lang, 1.0, Text::AntennaUsed),
                marker(lang, "p"),
                export_done(lang, "p", 1),
                export_failed(lang, "p", "q"),
                export_same(lang, "p"),
                export_cancelled(lang, "p"),
                sign_doubt(lang, Field::Lat, Problem::LatSign(true)),
                problem(lang, Problem::LatSign(true)),
                problem(lang, Problem::LonSign(false)),
                problem(lang, Problem::ManyBaseObs),
            ]
            .into_iter()
            .chain(Field::ALL.iter().map(|&f| field_label(lang, f).to_owned()))
            {
                assert!(!s.trim().is_empty());
            }
        }
        assert!(elapsed(Lang::En, 3725).ends_with("01:02:05"));
    }

    #[test]
    fn problem_messages_drop_the_label_hint() {
        assert_eq!(
            field_problem(Lang::En, Field::PhotoFolder, Problem::NoJpg),
            "Aerial photo folder: the folder holds no .jpg file"
        );
    }

    #[test]
    fn a_sign_problem_reads_as_one_sentence() {
        assert_eq!(
            field_problem(Lang::En, Field::Lat, Problem::LatSign(true)),
            "Base latitude should be negative (south) according to the RINEX header"
        );
    }

    #[test]
    fn card_dates_and_paths() {
        let at = |s| changed(Lang::En, UNIX_EPOCH + std::time::Duration::from_secs(s));
        assert_eq!(at(0), "Changed 1970-01-01 00:00 UTC");
        // leap day of a year divisible by 400, and the last minute of a year
        assert_eq!(at(951_825_599), "Changed 2000-02-29 11:59 UTC");
        assert_eq!(at(1_798_761_599), "Changed 2026-12-31 23:59 UTC");
        assert_eq!(at(1_798_761_600), "Changed 2027-01-01 00:00 UTC");
        assert_eq!(size(12_340_000), "12.3 MB");
        assert_eq!(size(7_000_000_000), "7.0 GB");
        assert_eq!(elide_middle("abcdef", 6), "abcdef");
        assert_eq!(elide_middle("abcdefgh", 5), "ab\u{2026}fgh");
        assert_eq!(elide_middle("éééé", 2), "é\u{2026}é");
        assert_eq!(elide_middle("abc", 0), "\u{2026}");
    }

    #[test]
    fn segment_texts() {
        assert_eq!(
            segment_counts(Lang::Id, 14, 13, 2),
            "14 jalur, 13 belokan, 2 transit"
        );
        assert_eq!(
            segment_counts(Lang::En, 14, 13, 2),
            "14 survey lines, 13 turns, 2 transits"
        );
        assert_eq!(
            segment_counts(Lang::En, 1, 1, 1),
            "1 survey line, 1 turn, 1 transit"
        );
        let name = segment_name(Lang::En, SegmentKind::Survey, Some(3));
        assert_eq!(
            segment_detail(Lang::En, &name, 130.0, 45.4, 1),
            "Survey line 3, start 2:10, duration 0:45, 1 point"
        );
        assert_eq!(clock(4500.0), "75:00");
    }
}
