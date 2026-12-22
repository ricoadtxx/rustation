//! Every user-visible string, in both languages (ADR-013).

use crate::options::{Field, Problem};
use crate::yaml::{FileError, Reason};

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
    ProjectFolder => ("Folder proyek (jalur lengkap)", "Project folder (full path)"),
    Create => ("Buat proyek", "Create project"),
    OpenProject => ("Buka proyek", "Open project"),
    FolderToOpen => ("Folder proyek yang dibuka", "Project folder to open"),
    Open => ("Buka", "Open"),
    Recent => ("Proyek terakhir", "Recent projects"),
    NoRecent => ("Belum ada proyek.", "No projects yet."),
    CloseProject => ("Tutup proyek", "Close project"),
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
    Options => ("Strip adjustment, GCP, dan sudut pindai", "Strip adjustment, GCP, and scan angle"),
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
        "EKF adalah posisi yang dihitung alat saat terbang; trajektori sendiri lebih teliti tetapi butuh data base station.",
        "The EKF is the position the unit computed in flight; an own trajectory is more accurate but needs base station data."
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
        "Untuk mengisi nilai di sini, pilih \"Ketik nilai\" di halaman Umum.",
        "To type values here, choose \"Typed values\" on the General page."
    ),
    NoteLidar => (
        "Boresight adalah sudut pemasangan sensor; lever arm adalah jarak sensor dari acuan IMU. Nilai LiDAR yang diketik berlaku sebagai satu pemasangan untuk semua beam. Isi ketiga angka atau kosongkan.",
        "Boresight is the mounting angle of the sensor; the lever arm is its offset from the IMU reference. Typed LiDAR values are one mounting for all beams. Fill all three numbers or none."
    ),
    NoteCamera => (
        "Nilai kamera hanya berpengaruh pada pewarnaan, bukan posisi titik. Kosongkan yang tidak diubah.",
        "Camera values only affect colouring, not point positions. Leave empty what you do not change."
    ),
    AdjustOn => ("Jalankan strip adjustment", "Run the strip adjustment"),
    NoteAdjust => (
        "Menyamakan tinggi antar jalur terbang yang bertumpang; waktu proses sekitar dua kali lebih lama.",
        "Matches the heights of overlapping flight lines; processing takes about twice as long."
    ),
    NoteGcp => (
        "GCP adalah titik kontrol di tanah. Berkas berisi baris \"ID X Y Z\": easting, northing UTM, dan tinggi elipsoid.",
        "A GCP is a surveyed ground point. The file has lines \"ID X Y Z\": UTM easting, northing, and ellipsoid height."
    ),
    NoteScan => (
        "Hanya titik dengan sudut pindai sampai batas ini yang ditulis. Kosongkan untuk semua.",
        "Only points within this scan angle are written. Leave empty for all."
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

pub fn read_as(lang: Lang, degrees: f64) -> String {
    format!("{}: {degrees:.7}°", lang.pick("Dibaca sebagai", "Read as"))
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
        CameraIndex => (
            "Nomor kamera (mulai dari 0)",
            "Camera number (starting at 0)",
        ),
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
        Problem::AllThree => (
            "isi ketiga angka (X, Y, Z) atau kosongkan semua",
            "fill all three numbers (X, Y, Z) or none",
        ),
        Problem::NothingTyped => (
            "belum ada nilai yang diketik",
            "no value has been typed yet",
        ),
        Problem::NotFullPath => ("bukan jalur lengkap", "is not a full path"),
        Problem::NotFile => ("berkas tidak ditemukan", "file not found"),
        Problem::NotFolder => ("folder tidak ditemukan", "folder not found"),
    };
    lang.pick(text.0, text.1).to_owned()
}

/// "label: problem".
pub fn field_problem(lang: Lang, field: Field, why: Problem) -> String {
    format!("{}: {}", field_label(lang, field), problem(lang, why))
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
                read_as(lang, 1.5),
                result_kept(lang, "p"),
                problem(lang, Problem::Range(0.0, 1.0)),
            ]
            .into_iter()
            .chain(Field::ALL.iter().map(|&f| field_label(lang, f).to_owned()))
            {
                assert!(!s.trim().is_empty());
            }
        }
        assert!(elapsed(Lang::En, 3725).ends_with("01:02:05"));
    }
}
