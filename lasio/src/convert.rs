//! Recompression of a LAS 1.4 PDRF 6/7 file between LAS and LAZ. See `SPEC.md`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read as _, Seek as _, SeekFrom, Write as _};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use crate::read::{BATCH_POINTS, check_header};
use crate::{Inner, LasioError, backend, shut};

/// Header bytes taken from the input after `las` has written its own: file source id to the
/// creation date (identification, global encoding, GUID), the legacy point counts (zero in our
/// files), the bounds (`las` would recompute them from the rounded points) and the LAS 1.4 counts.
const KEPT_HEADER_BYTES: [Range<usize>; 4] = [4..94, 107..131, 179..227, 247..375];
const HEADER_LEN: usize = 375;

/// Rewrites `input` (LAS 1.4, point format 6 or 7) to `output`; the output extension selects LAS
/// or LAZ. Returns the number of points. `progress(points_done, points_total)` runs before the
/// first batch and after each one; returning `false` stops with [`LasioError::Cancelled`]. The
/// output appears under its name only when complete.
pub fn convert(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    overwrite: bool,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<u64, LasioError> {
    let (input, output) = (input.as_ref(), output.as_ref());
    let laz = is_laz(output)?;
    let resolved_input = fs::canonicalize(input).map_err(|e| io_error(input, e))?;
    check_output(output, &[resolved_input], overwrite)?;
    let (mut reader, head) = open(input)?;
    let header = output_header(reader.header(), laz, output)?;
    publish(output, overwrite, header, |writer| {
        fill(writer, &mut reader, input, output, &head, progress)
    })
}

/// Whether the output extension asks for LAZ.
pub(crate) fn is_laz(output: &Path) -> Result<bool, LasioError> {
    match output
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("laz") => Ok(true),
        Some("las") => Ok(false),
        _ => Err(LasioError::Options("extension must be .las or .laz")),
    }
}

/// Refuses an output that is one of the (canonical) inputs, or that exists without `overwrite`.
pub(crate) fn check_output(
    output: &Path,
    inputs: &[PathBuf],
    overwrite: bool,
) -> Result<(), LasioError> {
    if fs::canonicalize(output).is_ok_and(|o| inputs.contains(&o)) {
        return Err(LasioError::Options("input and output are the same file"));
    }
    if !overwrite && output.symlink_metadata().is_ok() {
        return Err(LasioError::Options("the output file already exists"));
    }
    Ok(())
}

/// A reader of a LAS 1.4 PDRF 6/7 file that can be copied, and its raw header.
pub(crate) fn open(input: &Path) -> Result<(las::Reader, [u8; HEADER_LEN]), LasioError> {
    let io_in = |source| io_error(input, source);
    let mut file = File::open(input).map_err(io_in)?;
    if let Some(reason) = check_header(&mut file).map_err(io_in)? {
        return Err(bad(input, reason));
    }
    let mut head = [0; HEADER_LEN];
    file.seek(SeekFrom::Start(0)).map_err(io_in)?;
    file.read_exact(&mut head)
        .map_err(|_| bad(input, "not a LAS 1.4 file"))?;
    file.seek(SeekFrom::Start(0)).map_err(io_in)?;
    // `las` and `laz` can panic on corrupt input.
    let reader = guarded(input, || {
        las::Reader::new(BufReader::new(file)).map_err(|e| backend(input, e))
    })?;
    let version = reader.header().version();
    let format = reader.header().point_format().to_u8();
    if (version.major, version.minor) != (1, 4) || !matches!(format, Ok(6 | 7)) {
        return Err(bad(
            input,
            "only LAS 1.4 point formats 6 and 7 are converted",
        ));
    }
    if let Some(reason) = unsupported(&head, reader.header()) {
        return Err(bad(input, reason));
    }
    Ok((reader, head))
}

/// The header of the output: that of `source`, compressed or not.
pub(crate) fn output_header(
    source: &las::Header,
    laz: bool,
    output: &Path,
) -> Result<las::Header, LasioError> {
    let mut builder = las::Builder::from(source.clone());
    builder.point_format.is_compressed = laz;
    // `las` appends its own laszip record when compressing and keeps any old one.
    builder.vlrs.retain(|v| !las::laz::is_laszip_vlr(v));
    builder.into_header().map_err(|e| backend(output, e))
}

/// Writes through a temporary file that takes the name `output` only when `fill` succeeds.
/// `fill` must close the writer.
pub(crate) fn publish<T>(
    output: &Path,
    overwrite: bool,
    header: las::Header,
    fill: impl FnOnce(Inner) -> Result<T, LasioError>,
) -> Result<T, LasioError> {
    let Some(name) = output.file_name() else {
        return Err(LasioError::Options("output has no file name"));
    };
    let mut temp_name = name.to_os_string();
    temp_name.push(format!(".tmp-{}", std::process::id()));
    let temp: PathBuf = output.with_file_name(temp_name);

    // `create_new`: never truncate something that is already there.
    let out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| io_error(&temp, e))?;
    let result = las::Writer::new(BufWriter::new(out), header)
        .map_err(|e| backend(output, e))
        .and_then(fill)
        .and_then(|n| {
            // the copy may take minutes: the name can be taken by now
            if !overwrite && output.symlink_metadata().is_ok() {
                return Err(LasioError::Options("the output file already exists"));
            }
            fs::rename(&temp, output).map_err(|e| io_error(output, e))?;
            Ok(n)
        });
    if result.is_err() {
        // A failed removal does not replace the first error.
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Content of other software that `las` would drop or that would no longer be true in the copy.
fn unsupported(head: &[u8; HEADER_LEN], header: &las::Header) -> Option<&'static str> {
    let number = |r: Range<usize>| head[r].iter().rev().fold(0, |n, b| n << 8 | u64::from(*b));
    let legacy_points = number(107..111);
    if number(243..247) > 1 {
        Some("files with more than one extended record are not converted")
    } else if legacy_points != 0 && legacy_points != number(247..255) {
        Some("the two point counts of the header differ")
    } else if header.vlrs().iter().any(|v| v.user_id == "copc") {
        Some("COPC files are not converted")
    } else {
        None
    }
}

/// Copies the points, closes the writer and restores the header bytes of the input.
fn fill(
    mut writer: Inner,
    reader: &mut las::Reader,
    input: &Path,
    output: &Path,
    head: &[u8; HEADER_LEN],
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<u64, LasioError> {
    let copied = guarded(input, || copy(&mut writer, reader, input, output, progress));
    // Always closed here: `las` panics in `drop` when closing fails there.
    let closed = shut(writer).map_err(|e| backend(output, e));
    let n = copied?;
    let mut file = closed?;
    let io_out = |e| io_error(output, e);
    for range in KEPT_HEADER_BYTES {
        file.seek(SeekFrom::Start(range.start as u64))
            .map_err(io_out)?;
        file.write_all(&head[range]).map_err(io_out)?;
    }
    file.flush().map_err(io_out)?;
    file.get_ref().sync_all().map_err(io_out)?;
    Ok(n)
}

fn copy(
    writer: &mut Inner,
    reader: &mut las::Reader,
    input: &Path,
    output: &Path,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<u64, LasioError> {
    let total = reader.header().number_of_points();
    let mut done = 0;
    batches(reader, input, &mut done, total, progress, |data| {
        writer.write_points(data).map_err(|e| backend(output, e))
    })?;
    if !progress(done, total) {
        return Err(LasioError::Cancelled);
    }
    Ok(done)
}

/// Gives every point of `reader` to `each`, batch by batch, adding to `done` of `total`.
/// `progress` runs before each batch.
pub(crate) fn batches(
    reader: &mut las::Reader,
    input: &Path,
    done: &mut u64,
    total: u64,
    progress: &mut dyn FnMut(u64, u64) -> bool,
    mut each: impl FnMut(&las::PointData) -> Result<(), LasioError>,
) -> Result<(), LasioError> {
    let points = reader.header().number_of_points();
    let len = u64::from(reader.header().point_format().len()).max(1);
    // Bounds the buffer for records with many extra bytes, as `read_cloud` does.
    let batch = ((16 << 20) / len).clamp(1, BATCH_POINTS as u64);
    let mut data = las::PointDataBuilder::new()
        .for_header(reader.header())
        .build();
    let mut read = 0;
    while read < points {
        if !progress(*done, total) {
            return Err(LasioError::Cancelled);
        }
        let n = reader
            .fill_points(batch.min(points - read), &mut data)
            .map_err(|e| backend(input, e))?;
        if n == 0 || data.len() as u64 != n {
            return Err(bad(input, "fewer points than the header count"));
        }
        each(&data)?;
        read += n;
        *done = done.saturating_add(n);
    }
    Ok(())
}

pub(crate) fn guarded<T>(
    path: &Path,
    f: impl FnOnce() -> Result<T, LasioError>,
) -> Result<T, LasioError> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(bad(path, "corrupt file")))
}

pub(crate) fn bad(path: &Path, reason: &'static str) -> LasioError {
    LasioError::Backend {
        path: path.to_path_buf(),
        reason,
    }
}

pub(crate) fn io_error(path: &Path, source: io::Error) -> LasioError {
    LasioError::Io {
        path: path.to_path_buf(),
        source,
    }
}
