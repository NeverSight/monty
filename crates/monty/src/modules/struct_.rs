//! Python's `struct` module: `calcsize`, `pack`, `pack_into`, `unpack`,
//! `unpack_from` and `iter_unpack`, and `struct.error`.
//!
//! A format starts with an optional byte order: `@` (or none) for this host's
//! sizes and alignment, `=` for this host's byte order with standard sizes,
//! `<`, `>` or `!` for standard sizes in little or big endian. The codes are
//! `x c b B ? h H i I l L q Q n N e f d s p P`, each with an optional repeat
//! count; `n`, `N` and `P` exist only for `@`, as in CPython. The `Struct`
//! class is not provided.
//!
//! A number outside its field's range, a format that cannot be read and a
//! buffer of the wrong size raise `struct.error`; no field wraps or truncates.

use num_traits::ToPrimitive;

use crate::{
    args::{ArgValues, FromArgs},
    bytecode::{CallResult, VM},
    defer_drop,
    exception_private::{ExcType, ExcTypeExt, RunError, RunResult, SimpleException},
    intern::StaticStrings,
    modules::ModuleFunctions,
    py_value::PyValue,
    resource_checks::check_estimated_size,
    types::{Bytes, List, LongInt, Module, PyTrait, Tuple, TupleVec, Type, bytearray::export_buffer},
    value::Value,
};

/// The callables of the `struct` module.
#[monty_macros::explicit_discriminants(checksum = 0xa104_298b_3355_75ae)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, strum::Display, serde::Serialize, serde::Deserialize)]
#[strum(serialize_all = "snake_case")]
pub(crate) enum StructFunctions {
    Calcsize = 0,
    Pack = 1,
    Unpack = 2,
    UnpackFrom = 3,
    IterUnpack = 4,
    PackInto = 5,
}

/// Creates the `struct` module.
pub fn create_module(vm: &mut VM<'_>) -> Module {
    let mut module = Module::new(StaticStrings::Struct, vm.interns);
    for (name, function) in [
        (StaticStrings::Calcsize, StructFunctions::Calcsize),
        (StaticStrings::Pack, StructFunctions::Pack),
        (StaticStrings::Unpack, StructFunctions::Unpack),
        (StaticStrings::UnpackFrom, StructFunctions::UnpackFrom),
        (StaticStrings::IterUnpack, StructFunctions::IterUnpack),
        (StaticStrings::PackInto, StructFunctions::PackInto),
    ] {
        module.set_attr(name, Value::ModuleFunction(ModuleFunctions::Struct(function)), vm);
    }
    module.set_attr(StaticStrings::Error, Value::from(Type::StructError), vm);
    module
}

/// `struct.error` with \p message.
fn struct_error(message: impl Into<String>) -> RunError {
    SimpleException::new_msg(ExcType::StructError, message.into()).into()
}

/// One field of a layout: its code, its repeat count (the length of an `s` or
/// `p` field), where it starts and the width of one value.
#[derive(Clone, Copy)]
struct Field {
    code: u8,
    count: usize,
    offset: usize,
    width: usize,
}

/// A parsed format: its fields, total size, value count and byte order.
struct Layout {
    fields: Vec<Field>,
    size: usize,
    items: usize,
    little: bool,
}

impl Field {
    /// Values this field reads or writes: one for a byte string.
    fn items(&self) -> usize {
        match self.code {
            b'x' => 0,
            b's' | b'p' => 1,
            _ => self.count,
        }
    }
}

/// The width of one value of `code`, natively (`@`) or at the standard size.
fn width(code: u8, native: bool) -> RunResult<usize> {
    Ok(match code {
        b'x' | b'c' | b'b' | b'B' | b'?' | b's' | b'p' => 1,
        b'h' | b'H' | b'e' => 2,
        b'i' | b'I' | b'f' => 4,
        // `long` is 64 bits on 64-bit Unix and 32 bits on Windows.
        b'l' | b'L' if native && cfg!(all(target_pointer_width = "64", not(windows))) => 8,
        b'l' | b'L' => 4,
        b'q' | b'Q' | b'd' => 8,
        b'n' | b'N' | b'P' if native => size_of::<usize>(),
        _ => return Err(struct_error("bad char in struct format")),
    })
}

fn layout(format: &[u8]) -> RunResult<Layout> {
    let (native, little, mut text) = match format.first() {
        Some(b'@') => (true, cfg!(target_endian = "little"), &format[1..]),
        Some(b'=') => (false, cfg!(target_endian = "little"), &format[1..]),
        Some(b'<') => (false, true, &format[1..]),
        Some(b'>' | b'!') => (false, false, &format[1..]),
        _ => (true, cfg!(target_endian = "little"), format),
    };
    let mut fields = Vec::new();
    let mut size = 0usize;
    let mut items = 0usize;
    while let Some(&ch) = text.first() {
        if ch.is_ascii_whitespace() {
            text = &text[1..];
            continue;
        }
        let digits = text.iter().take_while(|c| c.is_ascii_digit()).count();
        let count = if digits == 0 {
            1
        } else {
            text[..digits]
                .iter()
                .try_fold(0usize, |total, digit| {
                    total.checked_mul(10)?.checked_add(usize::from(digit - b'0'))
                })
                .ok_or_else(|| struct_error("total struct size too long"))?
        };
        let Some(&code) = text.get(digits) else {
            return Err(struct_error("repeat count given without format specifier"));
        };
        let one = width(code, native)?;
        // Native layouts align each value to its own size.
        if native && one > 1 && !matches!(code, b's' | b'p') {
            size = size
                .div_ceil(one)
                .checked_mul(one)
                .ok_or_else(|| struct_error("total struct size too long"))?;
        }
        let field = Field {
            code,
            count,
            offset: size,
            width: one,
        };
        size = count
            .checked_mul(one)
            .and_then(|bytes| size.checked_add(bytes))
            .filter(|&total| isize::try_from(total).is_ok())
            .ok_or_else(|| struct_error("total struct size too long"))?;
        items = items.saturating_add(field.items());
        fields.push(field);
        text = &text[digits + 1..];
    }
    Ok(Layout {
        fields,
        size,
        items,
        little,
    })
}

/// Argument shape for `unpack_from(format, /, buffer, offset=0)`, the one
/// function whose later arguments may be named.
#[derive(FromArgs)]
#[from_args(name = "unpack_from")]
struct UnpackFromArgs {
    #[from_args(pos_only)]
    format: Value,
    buffer: Value,
    #[from_args(default)]
    offset: Option<Value>,
}

/// Dispatches a `struct` module function.
pub(super) fn call(vm: &mut VM<'_>, function: StructFunctions, args: ArgValues) -> RunResult<Value> {
    let values: Vec<Value> = if function == StructFunctions::UnpackFrom {
        let UnpackFromArgs { format, buffer, offset } = UnpackFromArgs::from_args(args, vm)?;
        [Some(format), Some(buffer), offset].into_iter().flatten().collect()
    } else {
        args.into_pos_only(&function.to_string(), vm.heap)?.collect()
    };
    defer_drop!(values, vm);
    let fits = match function {
        StructFunctions::Calcsize => values.len() == 1,
        StructFunctions::Unpack | StructFunctions::IterUnpack => values.len() == 2,
        StructFunctions::UnpackFrom => matches!(values.len(), 2 | 3),
        StructFunctions::Pack => !values.is_empty(),
        StructFunctions::PackInto => values.len() >= 3,
    };
    if !fits {
        return Err(ExcType::type_error(format!(
            "{function}() takes a format and the arguments of its layout ({} given)",
            values.len()
        )));
    }
    let format = match values[0].py_value(vm) {
        PyValue::Str(text) => text.as_str(vm).as_bytes().to_vec(),
        PyValue::Bytes(bytes) => bytes.as_slice(vm).to_vec(),
        _ => {
            return Err(ExcType::type_error(format!(
                "Struct() argument 1 must be a str or bytes object, not {}",
                values[0].py_type_name(vm)
            )));
        }
    };
    let layout = layout(&format)?;
    match function {
        StructFunctions::Calcsize => Ok(Value::Int(
            i64::try_from(layout.size).expect("a layout is at most isize::MAX bytes"),
        )),
        StructFunctions::Pack => {
            let bytes = pack(vm, &layout, &values[1..])?;
            Ok(Bytes::allocate(bytes, vm.heap))
        }
        StructFunctions::PackInto => pack_into(vm, &layout, &values[1], &values[2], &values[3..]),
        StructFunctions::Unpack => {
            let data = values[1].try_as_bytes(vm)?;
            if data.len() != layout.size {
                return Err(struct_error(format!(
                    "unpack requires a buffer of {} bytes",
                    layout.size
                )));
            }
            let data = data.to_vec();
            unpack(vm, &layout, &data)
        }
        StructFunctions::UnpackFrom => {
            let offset = match values.get(2) {
                Some(value) => value.as_ssize_index(vm)?,
                None => 0,
            };
            let data = values[1].try_as_bytes(vm)?;
            let length = data.len();
            let start = if offset < 0 {
                length
                    .checked_sub(offset.unsigned_abs())
                    .ok_or_else(|| struct_error(format!("offset {offset} out of range for {length}-byte buffer")))?
            } else {
                offset.unsigned_abs()
            };
            if start > length || layout.size > length - start {
                return Err(struct_error(format!(
                    "unpack_from requires a buffer of at least {} bytes for unpacking {} bytes at offset {start} \
                     (actual buffer size is {length})",
                    start.saturating_add(layout.size),
                    layout.size
                )));
            }
            let data = data[start..start + layout.size].to_vec();
            unpack(vm, &layout, &data)
        }
        StructFunctions::IterUnpack => iter_unpack(vm, &layout, &values[1]),
    }
}

/// One tuple of values from `data`, which is exactly the layout's size.
fn unpack(vm: &mut VM<'_>, layout: &Layout, data: &[u8]) -> RunResult<Value> {
    check_estimated_size(layout.items.saturating_mul(size_of::<Value>()), vm.heap.tracker())?;
    let mut out = TupleVec::with_capacity(layout.items);
    for field in &layout.fields {
        let span = &data[field.offset..field.offset + field.count * field.width];
        match field.code {
            b'x' => {}
            b's' => out.push(Bytes::allocate(span.to_vec(), vm.heap)),
            b'p' => {
                let length = span
                    .first()
                    .map_or(0, |&n| usize::from(n))
                    .min(span.len().saturating_sub(1));
                out.push(Bytes::allocate(
                    span.get(1..=length).unwrap_or_default().to_vec(),
                    vm.heap,
                ));
            }
            code => {
                for chunk in span.chunks_exact(field.width) {
                    out.push(scalar(vm, code, chunk, layout.little));
                }
            }
        }
    }
    Ok(Tuple::allocate(out, vm.heap))
}

/// The value of one scalar field.
fn scalar(vm: &mut VM<'_>, code: u8, bytes: &[u8], little: bool) -> Value {
    let mut word = [0u8; 8];
    word[..bytes.len()].copy_from_slice(bytes);
    if !little {
        word[..bytes.len()].reverse();
    }
    let bits = u64::from_le_bytes(word);
    let width = bytes.len();
    match code {
        b'c' => Bytes::allocate(vec![bytes[0]], vm.heap),
        b'?' => Value::Bool(bits != 0),
        b'e' => Value::Float(half_to_f64(u16::try_from(bits).expect("an e field is two bytes"))),
        b'f' => Value::Float(f64::from(f32::from_bits(
            u32::try_from(bits).expect("an f field is four bytes"),
        ))),
        b'd' => Value::Float(f64::from_bits(bits)),
        b'b' | b'h' | b'i' | b'l' | b'q' | b'n' => {
            // Shifted to the top and back, the sign bit extends.
            let shift = (8 - width) * 8;
            Value::Int((bits << shift).cast_signed() >> shift)
        }
        _ => LongInt::value_from_u128(u128::from(bits), vm.heap),
    }
}

/// The values of `buffer` read as consecutive copies of the layout.
fn iter_unpack(vm: &mut VM<'_>, layout: &Layout, buffer: &Value) -> RunResult<Value> {
    if layout.size == 0 {
        return Err(struct_error("cannot iteratively unpack with a struct of length 0"));
    }
    let data = buffer.try_as_bytes(vm)?;
    if data.len() % layout.size != 0 {
        return Err(struct_error(format!(
            "iterative unpacking requires a buffer of a multiple of {} bytes",
            layout.size
        )));
    }
    let data = data.to_vec();
    let count = data.len() / layout.size;
    check_estimated_size(
        count
            .saturating_mul(layout.items.saturating_add(1))
            .saturating_mul(size_of::<Value>()),
        vm.heap.tracker(),
    )?;
    let mut tuples = Vec::with_capacity(count);
    for (index, chunk) in data.chunks_exact(layout.size).enumerate() {
        vm.heap.tracker().check_time_every(index)?;
        tuples.push(unpack(vm, layout, chunk)?);
    }
    let list = List::allocate(tuples, vm.heap);
    defer_drop!(list, vm);
    match list.py_iter(vm)? {
        CallResult::Value(iterator) => Ok(iterator),
        _ => unreachable!("a list's iterator is a value"),
    }
}

/// `pack_into(format, buffer, offset, *values)`: the packed bytes written over
/// a writable buffer from `offset`.
fn pack_into(vm: &mut VM<'_>, layout: &Layout, buffer: &Value, offset: &Value, values: &[Value]) -> RunResult<Value> {
    let PyValue::ByteArray(target) = buffer.py_value(vm) else {
        return Err(ExcType::type_error(format!(
            "argument must be read-write bytes-like object, not {}",
            buffer.py_type_name(vm)
        )));
    };
    let offset = offset.as_ssize_index(vm)?;
    // The values convert while the buffer is held, so it cannot be resized.
    let export = export_buffer(target.id(), vm);
    defer_drop!(export, vm);
    let bytes = pack(vm, layout, values)?;
    let length = target.get(vm.heap).as_slice().len();
    let start = if offset < 0 {
        length
            .checked_sub(offset.unsigned_abs())
            .ok_or_else(|| struct_error(format!("offset {offset} out of range for {length}-byte buffer")))?
    } else {
        offset.unsigned_abs()
    };
    if start > length || bytes.len() > length - start {
        return Err(struct_error(format!(
            "pack_into requires a buffer of at least {} bytes for packing {} bytes at offset {start} \
             (actual buffer size is {length})",
            start.saturating_add(bytes.len()),
            bytes.len()
        )));
    }
    target.get_mut(vm.heap).as_mut_slice()[start..start + bytes.len()].copy_from_slice(&bytes);
    Ok(Value::None)
}

/// The bytes of `values` laid out as the format says.
fn pack(vm: &mut VM<'_>, layout: &Layout, values: &[Value]) -> RunResult<Vec<u8>> {
    if values.len() != layout.items {
        return Err(struct_error(format!(
            "pack expected {} items for packing (got {})",
            layout.items,
            values.len()
        )));
    }
    check_estimated_size(layout.size, vm.heap.tracker())?;
    let mut out = vec![0u8; layout.size];
    let mut next = values.iter();
    for field in &layout.fields {
        let span = field.offset..field.offset + field.count * field.width;
        match field.code {
            b'x' => {}
            b's' | b'p' => {
                let value = next.next().expect("item count matches the format");
                let Some(bytes) = value.as_buffer(vm) else {
                    return Err(struct_error(format!(
                        "argument for '{}' must be a bytes object",
                        field.code as char
                    )));
                };
                let room = &mut out[span];
                if field.code == b's' {
                    let taken = bytes.len().min(room.len());
                    room[..taken].copy_from_slice(&bytes[..taken]);
                } else if let Some((length, rest)) = room.split_first_mut() {
                    let taken = bytes.len().min(rest.len()).min(255);
                    rest[..taken].copy_from_slice(&bytes[..taken]);
                    *length = u8::try_from(taken).expect("at most 255 bytes are taken");
                }
            }
            code => {
                for index in 0..field.count {
                    let value = next.next().expect("item count matches the format");
                    let bits = scalar_bits(vm, code, field.width, value)?;
                    let word = bits.to_le_bytes();
                    let at = field.offset + index * field.width;
                    let place = &mut out[at..at + field.width];
                    if layout.little {
                        place.copy_from_slice(&word[..field.width]);
                    } else {
                        for (slot, byte) in place.iter_mut().zip(word[..field.width].iter().rev()) {
                            *slot = *byte;
                        }
                    }
                }
            }
        }
    }
    Ok(out)
}

/// The bits of one scalar value of `code`, refused when it does not fit.
fn scalar_bits(vm: &mut VM<'_>, code: u8, width: usize, value: &Value) -> RunResult<u64> {
    match code {
        b'c' => match value.as_buffer(vm) {
            Some(&[byte]) => Ok(u64::from(byte)),
            _ => Err(struct_error("char format requires a bytes object of length 1")),
        },
        b'?' => Ok(u64::from(value.py_bool_sync(vm)?)),
        b'e' | b'f' | b'd' => {
            let number = value
                .py_float(vm)?
                .ok_or_else(|| struct_error("required argument is not a float"))?;
            match code {
                b'd' => Ok(number.to_bits()),
                b'f' if number.is_finite() && to_binary32(number).is_infinite() => {
                    Err(ExcType::overflow_error("float too large to pack with f format"))
                }
                b'f' => Ok(u64::from(to_binary32(number).to_bits())),
                _ => f64_to_half(number)
                    .map(u64::from)
                    .ok_or_else(|| ExcType::overflow_error("float too large to pack with e format")),
            }
        }
        _ => {
            let index = match value.py_index_sync(vm) {
                Ok(index) => index,
                Err(error) if error.is_catchable(ExcType::TypeError) => {
                    return Err(struct_error("required argument is not an integer"));
                }
                Err(error) => return Err(error),
            };
            defer_drop!(index, vm);
            let wide = match index {
                Value::Int(number) => Some(i128::from(*number)),
                Value::Bool(flag) => Some(i128::from(*flag)),
                _ => index.as_long_int(vm).and_then(ToPrimitive::to_i128),
            };
            let bits = u32::try_from(width * 8).expect("a scalar is at most eight bytes");
            let (low, high) = if code.is_ascii_lowercase() {
                (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
            } else {
                (0, (1i128 << bits) - 1)
            };
            match wide {
                Some(number) if (low..=high).contains(&number) => Ok(low_bits(number)),
                _ => Err(struct_error(format!(
                    "'{}' format requires {low} <= number <= {high}",
                    code as char
                ))),
            }
        }
    }
}

/// binary64 rounded to the nearest binary32, as CPython's `f` format packs it.
#[expect(clippy::cast_possible_truncation, reason = "the f format rounds to binary32")]
fn to_binary32(number: f64) -> f32 {
    number as f32
}

/// The low 64 bits of a range-checked integer: its two's complement form.
fn low_bits(number: i128) -> u64 {
    u64::from_le_bytes(number.to_le_bytes()[..8].try_into().expect("eight bytes"))
}

/// IEEE 754 binary16 to binary64.
fn half_to_f64(half: u16) -> f64 {
    let sign = if half & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = i32::from((half >> 10) & 0x1f);
    let mantissa = f64::from(half & 0x3ff);
    sign * match exponent {
        0 => mantissa * 2f64.powi(-24),
        0x1f if mantissa == 0.0 => f64::INFINITY,
        0x1f => f64::NAN,
        _ => (1.0 + mantissa / 1024.0) * 2f64.powi(exponent - 15),
    }
}

/// binary64 to IEEE 754 binary16, rounding to nearest even; none when the
/// value is too large, as CPython refuses it.
fn f64_to_half(value: f64) -> Option<u16> {
    let sign: u16 = if value.is_sign_negative() { 0x8000 } else { 0 };
    if value.is_nan() {
        return Some(sign | 0x7e00);
    }
    let magnitude = value.abs();
    if magnitude.is_infinite() {
        return Some(sign | 0x7c00);
    }
    // In units of the smallest subnormal, 2**-24, then rounded to even.
    let scaled = magnitude * 2f64.powi(24);
    if scaled < 1024.0 {
        // Rounding may reach 1024: the smallest normal, the same bits.
        return Some(sign | half_field(scaled.round_ties_even()));
    }
    // The binary exponent, exactly, from the double's own bits: a magnitude
    // at or above 2**-14 is a normal double.
    let mut exponent = ((magnitude.to_bits() >> 52) & 0x7ff) as i32 - 1023;
    let mut mantissa = ((magnitude / 2f64.powi(exponent) - 1.0) * 1024.0).round_ties_even();
    if mantissa >= 1024.0 {
        mantissa -= 1024.0;
        exponent += 1;
    }
    if exponent > 15 {
        return None;
    }
    let biased = u16::try_from(exponent + 15).expect("a normal half exponent is 1 to 30");
    Some(sign | (biased << 10) | half_field(mantissa))
}

/// A whole number from 0 to 1024 as the bits of a half-precision field.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "callers pass whole numbers from 0 to 1024"
)]
fn half_field(value: f64) -> u16 {
    value as u16
}
