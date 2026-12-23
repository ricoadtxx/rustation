//! Several LAS 1.4 PDRF 6/7 files into one. See `SPEC.md`.

use std::fs;
use std::io::{Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};

use crate::convert::{
    bad, batches, check_output, guarded, io_error, is_laz, open, output_header, publish,
};
use crate::{Inner, LEGACY_COUNTS_LEN, LEGACY_COUNTS_OFFSET, LasioError, backend, shut};

/// Byte of `point_source_id` in a PDRF 6 or 7 record; x, y and z are the first three `i32`.
const SOURCE_ID_AT: usize = 20;

/// Result of [`merge`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    pub points: u64,
    /// Per input, what was added to its non-zero `point_source_id`.
    pub id_shifts: Vec<u16>,
}

struct Input<'a> {
    path: &'a Path,
    reader: las::Reader,
    /// Added to the stored x, y, z so that they mean the same with the output offset.
    shift: [i64; 3],
}

/// Writes the points of `inputs` (at least two, LAS 1.4 point format 6 or 7, same point format,
/// CRS, scale, extra bytes and GPS time type) to `output`, in input order. The output takes the
/// header and the offset of the first input. The non-zero `point_source_id` of each later input is
/// shifted past the highest id before it. All inputs are checked before anything is written.
/// `progress` and the output file behave as in [`crate::convert`].
pub fn merge(
    inputs: &[impl AsRef<Path>],
    output: impl AsRef<Path>,
    overwrite: bool,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<Merged, LasioError> {
    let output = output.as_ref();
    let laz = is_laz(output)?;
    if inputs.len() < 2 {
        return Err(LasioError::Options("merging needs at least two inputs"));
    }
    let mut resolved: Vec<PathBuf> = Vec::new();
    for path in inputs.iter().map(AsRef::as_ref) {
        let full = fs::canonicalize(path).map_err(|e| io_error(path, e))?;
        if resolved.contains(&full) {
            return Err(bad(path, "the same input is given twice"));
        }
        resolved.push(full);
    }
    check_output(output, &resolved, overwrite)?;

    let mut open_inputs: Vec<Input> = Vec::new();
    for path in inputs.iter().map(AsRef::as_ref) {
        let (reader, _) = open(path)?;
        let shift = match open_inputs.first() {
            Some(first) => {
                offset_shift(first.reader.header(), reader.header()).map_err(|r| bad(path, r))?
            }
            None => [0; 3],
        };
        open_inputs.push(Input {
            path,
            reader,
            shift,
        });
    }
    let Some(first) = open_inputs.first() else {
        return Err(LasioError::Options("merging needs at least two inputs"));
    };
    let header = output_header(first.reader.header(), laz, output)?;
    let total = open_inputs.iter().fold(0u64, |n, i| {
        n.saturating_add(i.reader.header().number_of_points())
    });
    publish(output, overwrite, header, |mut writer| {
        let copied = append(&mut writer, &mut open_inputs, total, output, progress);
        // Always closed here: `las` panics in `drop` when closing fails there.
        let closed = shut(writer).map_err(|e| backend(output, e));
        let merged = copied?;
        let mut file = closed?;
        let io_out = |e| io_error(output, e);
        // `las` fills the legacy 32-bit counts, but LAS 1.4 requires zero for PDRF 6+.
        file.seek(SeekFrom::Start(LEGACY_COUNTS_OFFSET))
            .map_err(io_out)?;
        file.write_all(&[0; LEGACY_COUNTS_LEN]).map_err(io_out)?;
        file.flush().map_err(io_out)?;
        file.get_ref().sync_all().map_err(io_out)?;
        Ok(merged)
    })
}

/// Why `next` cannot be appended to `first`, or the shift of its stored coordinates.
fn offset_shift(first: &las::Header, next: &las::Header) -> Result<[i64; 3], &'static str> {
    let (a, b) = (first.point_format(), next.point_format());
    if a.to_u8().ok() != b.to_u8().ok() {
        return Err("point format differs from the first input (coloured and uncoloured)");
    }
    // Projection records say the CRS; record 4 of `LASF_Spec` describes the extra bytes.
    let records = |h: &las::Header, user: &str, only: Option<u16>| {
        h.all_vlrs()
            .filter(|v| v.user_id == user && only.is_none_or(|id| v.record_id == id))
            .map(|v| (v.record_id, v.data.clone()))
            .collect::<Vec<_>>()
    };
    if records(first, "LASF_Projection", None) != records(next, "LASF_Projection", None)
        || first.has_wkt_crs() != next.has_wkt_crs()
    {
        return Err("coordinate reference system differs from the first input");
    }
    if a.extra_bytes != b.extra_bytes
        || records(first, "LASF_Spec", Some(4)) != records(next, "LASF_Spec", Some(4))
    {
        return Err("extra bytes differ from the first input");
    }
    if first.gps_time_type() != next.gps_time_type() {
        return Err("GPS time type differs from the first input");
    }
    let (a, b) = (first.transforms(), next.transforms());
    let mut shift = [0; 3];
    for (out, (to, from)) in shift.iter_mut().zip([(a.x, b.x), (a.y, b.y), (a.z, b.z)]) {
        if to.scale.to_bits() != from.scale.to_bits() {
            return Err("coordinate scale differs from the first input");
        }
        let steps = ((from.offset - to.offset) / to.scale).round();
        if !steps.is_finite() {
            return Err("coordinate offset or scale is not usable");
        }
        // saturates; an absurd value then fails the `i32` check of the first point
        *out = steps as i64;
    }
    Ok(shift)
}

fn append(
    writer: &mut Inner,
    inputs: &mut [Input],
    total: u64,
    output: &Path,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<Merged, LasioError> {
    let mut out = las::PointDataBuilder::new()
        .for_header(writer.header())
        .build();
    let record = out.record_len().max(1);
    let (mut done, mut highest) = (0, 0u16);
    let mut id_shifts = Vec::new();
    for input in inputs {
        let (path, shift) = (input.path, input.shift);
        let id_shift = highest;
        id_shifts.push(id_shift);
        guarded(path, || {
            batches(
                &mut input.reader,
                path,
                &mut done,
                total,
                progress,
                |data| {
                    let bytes = out.resize_for(data.len());
                    if bytes.len() != data.raw_bytes().len() {
                        return Err(bad(path, "record length differs from the first input"));
                    }
                    bytes.copy_from_slice(data.raw_bytes());
                    for point in bytes.chunks_exact_mut(record) {
                        patch(point, shift, id_shift, &mut highest).map_err(|r| bad(path, r))?;
                    }
                    writer.write_points(&out).map_err(|e| backend(output, e))
                },
            )
        })?;
    }
    if !progress(done, total) {
        return Err(LasioError::Cancelled);
    }
    Ok(Merged {
        points: done,
        id_shifts,
    })
}

/// Re-encodes one record for the output offset and flight-line numbering.
fn patch(
    record: &mut [u8],
    shift: [i64; 3],
    id_shift: u16,
    highest: &mut u16,
) -> Result<(), &'static str> {
    const SHORT: &str = "point record too short";
    for (axis, shift) in shift.into_iter().enumerate() {
        let field = record
            .get_mut(axis * 4..)
            .and_then(<[u8]>::first_chunk_mut::<4>)
            .ok_or(SHORT)?;
        let moved = i64::from(i32::from_le_bytes(*field))
            .checked_add(shift)
            .and_then(|v| i32::try_from(v).ok())
            .ok_or("coordinate outside the range of the first input's offset")?;
        *field = moved.to_le_bytes();
    }
    let field = record
        .get_mut(SOURCE_ID_AT..)
        .and_then(<[u8]>::first_chunk_mut::<2>)
        .ok_or(SHORT)?;
    let id = u16::from_le_bytes(*field);
    if id != 0 {
        let id = id
            .checked_add(id_shift)
            .ok_or("flight line numbers would exceed 65535")?;
        *field = id.to_le_bytes();
        *highest = (*highest).max(id);
    }
    Ok(())
}
