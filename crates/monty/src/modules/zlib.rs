//! Python's `zlib` module: one-shot `compress` and `decompress` in the zlib,
//! raw deflate and gzip framings that `wbits` selects, `crc32`, `adler32`, the
//! format constants and `zlib.error`.
//!
//! Decompression grows its output under the interpreter's memory limit, so a
//! small stream that expands without bound stops at the limit instead of
//! exhausting the host. The streaming `compressobj` and `decompressobj` are
//! not provided. `compress` produces a valid stream that may differ byte for
//! byte from CPython's, whose zlib chooses other matches.

use miniz_oxide::{
    DataFormat, MZError, MZFlush, MZStatus,
    deflate::{compress_to_vec, compress_to_vec_zlib},
    inflate::stream::{InflateState, inflate},
};

use crate::{
    args::{ArgValues, FromArgs},
    bytecode::VM,
    defer_drop,
    exception_private::{ExcType, ExcTypeExt, RunError, RunResult, SimpleException},
    intern::StaticStrings,
    modules::{
        ModuleFunctions,
        binascii::{crc32, wrapping_u32},
    },
    resource_checks::check_estimated_size,
    types::{Bytes, Module, Type, bytearray::export_buffer},
    value::Value,
};

/// The callables of the `zlib` module.
#[monty_macros::explicit_discriminants(checksum = 0xda35_7435_4644_7f6c)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, strum::Display, serde::Serialize, serde::Deserialize)]
#[strum(serialize_all = "snake_case")]
pub(crate) enum ZlibFunctions {
    Compress = 0,
    Decompress = 1,
    Crc32 = 2,
    Adler32 = 3,
}

/// The integer constants CPython's `zlib` defines and scripts pass back.
const CONSTANTS: &[(StaticStrings, i64)] = &[
    (StaticStrings::MaxWbits, 15),
    (StaticStrings::Deflated, 8),
    (StaticStrings::DefMemLevel, 8),
    (StaticStrings::DefBufSize, 16384),
    (StaticStrings::ZNoCompression, 0),
    (StaticStrings::ZBestSpeed, 1),
    (StaticStrings::ZBestCompression, 9),
    (StaticStrings::ZDefaultCompression, -1),
];

/// Creates the `zlib` module.
pub fn create_module(vm: &mut VM<'_>) -> Module {
    let mut module = Module::new(StaticStrings::Zlib, vm.interns);
    for (name, function) in [
        (StaticStrings::Compress, ZlibFunctions::Compress),
        (StaticStrings::Decompress, ZlibFunctions::Decompress),
        (StaticStrings::Crc32, ZlibFunctions::Crc32),
        (StaticStrings::Adler32, ZlibFunctions::Adler32),
    ] {
        module.set_attr(name, Value::ModuleFunction(ModuleFunctions::Zlib(function)), vm);
    }
    for &(name, value) in CONSTANTS {
        module.set_attr(name, Value::Int(value), vm);
    }
    module.set_attr(StaticStrings::Error, Value::from(Type::ZlibError), vm);
    module
}

/// `zlib.error` with \p message.
fn zlib_error(message: impl Into<String>) -> RunError {
    SimpleException::new_msg(ExcType::ZlibError, message.into()).into()
}

/// Argument shape for `compress(data, /, level=-1, wbits=15)`.
#[derive(FromArgs)]
#[from_args(name = "compress")]
struct CompressArgs {
    #[from_args(pos_only)]
    data: Value,
    #[from_args(default = -1)]
    level: i64,
    #[from_args(default = 15)]
    wbits: i64,
}

/// Argument shape for `decompress(data, /, wbits=15, bufsize=16384)`.
#[derive(FromArgs)]
#[from_args(name = "decompress")]
struct DecompressArgs {
    #[from_args(pos_only)]
    data: Value,
    #[from_args(default = 15)]
    wbits: i64,
    #[from_args(default = 16384)]
    bufsize: i64,
}

/// Argument shape for `crc32(data, value=0, /)` and `adler32(data, value=1, /)`.
#[derive(FromArgs)]
#[from_args(name = "checksum", style = unpack)]
struct ChecksumArgs {
    #[from_args(pos_only)]
    data: Value,
    #[from_args(pos_only, default)]
    value: Option<Value>,
}

/// Dispatches a `zlib` module function.
pub(super) fn call(vm: &mut VM<'_>, function: ZlibFunctions, args: ArgValues) -> RunResult<Value> {
    match function {
        ZlibFunctions::Compress => {
            let CompressArgs { data, level, wbits } = CompressArgs::from_args(args, vm)?;
            defer_drop!(data, vm);
            let input = data.try_as_bytes(vm)?;
            let level = match level {
                -1 => 6,
                0..=9 => u8::try_from(level).expect("levels 0 to 9 fit a byte"),
                _ => return Err(zlib_error("Bad compression level")),
            };
            check_estimated_size(
                input.len().saturating_add(input.len() / 8).saturating_add(64),
                vm.heap.tracker(),
            )?;
            let output = match wbits {
                9..=15 => compress_to_vec_zlib(input, level),
                -15..=-9 => compress_to_vec(input, level),
                25..=31 => gzip(input, level),
                _ => return Err(ExcType::value_error("Invalid initialization option")),
            };
            Ok(Bytes::allocate(output, vm.heap))
        }
        ZlibFunctions::Decompress => {
            let DecompressArgs { data, wbits, bufsize } = DecompressArgs::from_args(args, vm)?;
            defer_drop!(data, vm);
            if bufsize < 0 {
                return Err(ExcType::value_error("bufsize must be non-negative"));
            }
            let input = data.try_as_bytes(vm)?.to_vec();
            let output = decompress(&input, wbits, vm)?;
            Ok(Bytes::allocate(output, vm.heap))
        }
        ZlibFunctions::Crc32 | ZlibFunctions::Adler32 => {
            let ChecksumArgs { data, value } = ChecksumArgs::from_args(args, vm)?;
            defer_drop!(data, vm);
            defer_drop!(value, vm);
            let export = data.ref_id().and_then(|id| export_buffer(id, vm));
            defer_drop!(export, vm);
            let crc = function == ZlibFunctions::Crc32;
            let seed = match value {
                None => u32::from(!crc),
                Some(value) => {
                    data.try_as_bytes(vm)?;
                    wrapping_u32(value, vm)?
                }
            };
            let bytes = data.try_as_bytes(vm)?;
            let checksum = if crc { crc32(bytes, seed) } else { adler32(bytes, seed) };
            Ok(Value::Int(i64::from(checksum)))
        }
    }
}

/// The Adler-32 of `data`, continuing from `seed`.
fn adler32(data: &[u8], seed: u32) -> u32 {
    const MODULUS: u32 = 65521;
    // The most bytes whose sums cannot overflow 32 bits before a reduction.
    const RUN: usize = 5552;
    let (mut a, mut b) = (seed & 0xffff, seed >> 16);
    for run in data.chunks(RUN) {
        for &byte in run {
            a += u32::from(byte);
            b += a;
        }
        a %= MODULUS;
        b %= MODULUS;
    }
    (b << 16) | a
}

/// `data` deflated in a gzip member with no name and no time.
fn gzip(data: &[u8], level: u8) -> Vec<u8> {
    let deflated = compress_to_vec(data, level);
    let mut out = Vec::with_capacity(deflated.len() + 18);
    // Magic, deflate, no flags, no time, and the extra flags zlib writes for
    // the slowest and fastest levels; the system is unknown (255).
    let extra = match level {
        9 => 2,
        1 => 4,
        _ => 0,
    };
    out.extend_from_slice(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, extra, 255]);
    out.extend_from_slice(&deflated);
    out.extend_from_slice(&crc32(data, 0).to_le_bytes());
    out.extend_from_slice(&size_mod_2_32(data.len()).to_le_bytes());
    out
}

/// A size as gzip records it: modulo 2**32.
fn size_mod_2_32(size: usize) -> u32 {
    u32::try_from(size & 0xffff_ffff).expect("masked below 2**32")
}

/// The bytes `wbits` says `input` holds: zlib (8..15, or 0 for the window
/// its header names), raw deflate (-15..-8), gzip (24..31) or either of the
/// first and the last (40..47).
fn decompress(input: &[u8], wbits: i64, vm: &mut VM<'_>) -> RunResult<Vec<u8>> {
    let is_gzip = input.starts_with(&[0x1f, 0x8b]);
    match wbits {
        0 | 8..=15 => Ok(inflate_all(input, DataFormat::Zlib, vm)?.0),
        -15..=-8 => Ok(inflate_all(input, DataFormat::Raw, vm)?.0),
        24..=31 => gunzip(input, vm),
        40..=47 if is_gzip => gunzip(input, vm),
        40..=47 => Ok(inflate_all(input, DataFormat::Zlib, vm)?.0),
        _ => Err(zlib_error(
            "Error -2 while preparing to decompress data: inconsistent stream state",
        )),
    }
}

/// The contents of a gzip member, checked against its trailer.
fn gunzip(input: &[u8], vm: &mut VM<'_>) -> RunResult<Vec<u8>> {
    let truncated = || zlib_error("Error -5 while decompressing data: incomplete or truncated stream");
    if input.len() < 10 {
        return Err(truncated());
    }
    if !input.starts_with(&[0x1f, 0x8b]) {
        return Err(zlib_error("Error -3 while decompressing data: incorrect header check"));
    }
    if input[2] != 8 {
        return Err(zlib_error(
            "Error -3 while decompressing data: unknown compression method",
        ));
    }
    let flags = input[3];
    let mut at = 10usize;
    if flags & 4 != 0 {
        let length = input.get(at..at + 2).ok_or_else(truncated)?;
        at += 2 + usize::from(u16::from_le_bytes([length[0], length[1]]));
    }
    for present in [flags & 8 != 0, flags & 16 != 0] {
        if present {
            let end = input
                .get(at..)
                .and_then(|rest| rest.iter().position(|&b| b == 0))
                .ok_or_else(truncated)?;
            at += end + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let body = input.get(at..).ok_or_else(truncated)?;
    let (output, consumed) = inflate_all(body, DataFormat::Raw, vm)?;
    let trailer = body.get(consumed..consumed + 8).ok_or_else(truncated)?;
    if u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]) != crc32(&output, 0) {
        return Err(zlib_error("Error -3 while decompressing data: incorrect data check"));
    }
    if u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]) != size_mod_2_32(output.len()) {
        return Err(zlib_error("Error -3 while decompressing data: incorrect length check"));
    }
    Ok(output)
}

/// One stream of `format` from the start of `input`, and the input bytes it
/// took; bytes after the stream's end are left, as CPython leaves them.
fn inflate_all(input: &[u8], format: DataFormat, vm: &mut VM<'_>) -> RunResult<(Vec<u8>, usize)> {
    let mut state = InflateState::new_boxed(format);
    let mut output: Vec<u8> = Vec::new();
    let mut written = 0usize;
    let mut consumed = 0usize;
    let mut step = input.len().saturating_mul(4).clamp(16 * 1024, 1 << 20);
    for round in 0usize.. {
        vm.heap.tracker().check_time_every(round)?;
        if written == output.len() {
            let grown = output.len().saturating_add(step);
            check_estimated_size(grown, vm.heap.tracker())?;
            output.resize(grown, 0);
            step = step.saturating_mul(2).min(64 << 20);
        }
        let result = inflate(&mut state, &input[consumed..], &mut output[written..], MZFlush::None);
        consumed += result.bytes_consumed;
        written += result.bytes_written;
        let progressed = result.bytes_consumed != 0 || result.bytes_written != 0;
        match result.status {
            Ok(MZStatus::StreamEnd) => {
                output.truncate(written);
                return Ok((output, consumed));
            }
            Ok(_) | Err(MZError::Buf) if consumed < input.len() || written == output.len() => {
                if !progressed && written < output.len() {
                    return Err(zlib_error("Error -3 while decompressing data: invalid stream"));
                }
            }
            Ok(_) | Err(MZError::Buf) => {
                return Err(zlib_error(
                    "Error -5 while decompressing data: incomplete or truncated stream",
                ));
            }
            Err(MZError::Data) => {
                return Err(zlib_error(match format {
                    DataFormat::Zlib if consumed < 2 => "Error -3 while decompressing data: incorrect header check",
                    _ => "Error -3 while decompressing data: invalid compressed data",
                }));
            }
            Err(_) => {
                return Err(zlib_error(
                    "Error -2 while decompressing data: inconsistent stream state",
                ));
            }
        }
    }
    unreachable!("the loop returns")
}
