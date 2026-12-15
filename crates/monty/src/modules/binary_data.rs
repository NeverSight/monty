//! In-memory scalar data formats and ASCII constants for offline calculations.
use crate::{
    args::ArgValues,
    bytecode::VM,
    defer_drop,
    exception_private::{ExcType, ExcTypeExt, RunResult},
    intern::StaticStrings as S,
    modules::{ModuleFunctions, base64::encode_input},
    resource_checks::check_estimated_size,
    types::{LongInt, Module, PyTrait, TupleVec, allocate_string, allocate_tuple, bytes::allocate_bytes},
    value::Value,
};

pub(super) fn strings(vm: &mut VM<'_>) -> Module {
    let mut module = Module::new(S::StringAttr, vm.interns);
    let digits = "0123456789";
    let lower = "abcdefghijklmnopqrstuvwxyz";
    let upper = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let letters = format!("{lower}{upper}");
    let punctuation = r##"!"#$%&'()*+,-./:;<=>?@[\]^_`{|}~"##;
    let whitespace = " \t\n\r\x0b\x0c";
    let printable = format!("{digits}{letters}{punctuation}{whitespace}");
    for (key, text) in [
        (S::AsciiLowercase, lower),
        (S::AsciiUppercase, upper),
        (S::AsciiLetters, letters.as_str()),
        (S::Digits, digits),
        (S::Octdigits, "01234567"),
        (S::Hexdigits, "0123456789abcdefABCDEF"),
        (S::Punctuation, punctuation),
        (S::Whitespace, whitespace),
        (S::Printable, printable.as_str()),
    ] {
        module.set_attr(key, allocate_string(text, vm.heap), vm);
    }
    module
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, strum::Display, serde::Serialize, serde::Deserialize)]
#[strum(serialize_all = "snake_case")]
pub(crate) enum Function {
    Calcsize,
    Pack,
    Unpack,
    UnpackFrom,
}

pub(super) fn structure(vm: &mut VM<'_>) -> Module {
    let mut module = Module::new(S::Struct, vm.interns);
    for (key, function) in [
        (S::Calcsize, Function::Calcsize),
        (S::Pack, Function::Pack),
        (S::Unpack, Function::Unpack),
        (S::UnpackFrom, Function::UnpackFrom),
    ] {
        module.set_attr(key, Value::ModuleFunction(ModuleFunctions::Struct(function)), vm);
    }
    module
}

// Only standard layouts have platform-independent field sizes and no implicit padding.
fn fields(mut text: &[u8], mut visit: impl FnMut(u8, usize, usize)) -> RunResult<()> {
    while let Some(&ch) = text.first() {
        if ch.is_ascii_whitespace() {
            text = &text[1..];
            continue;
        }
        let n = text.iter().take_while(|c| c.is_ascii_digit()).count();
        let count = if n == 0 {
            1
        } else {
            str::from_utf8(&text[..n])
                .unwrap()
                .parse::<usize>()
                .map_err(|_| ExcType::value_error("repeat count out of range"))?
        };
        let Some(&code) = text.get(n) else {
            return Err(ExcType::value_error("expected format code"));
        };
        let width = match code {
            b'x' | b'?' | b'b' | b'B' => 1,
            b'h' | b'H' => 2,
            b'i' | b'I' | b'l' | b'L' | b'f' => 4,
            b'q' | b'Q' | b'd' => 8,
            _ => return Err(ExcType::value_error("unsupported struct scalar format")),
        };
        visit(code, count, width);
        text = &text[n + 1..];
    }
    Ok(())
}

pub(super) fn call(vm: &mut VM<'_>, function: Function, args: ArgValues) -> RunResult<Value> {
    let values: Vec<Value> = args.into_pos_only(&function.to_string(), vm.heap)?.collect();
    defer_drop!(values, vm);
    if !matches!(
        (function, values.len()),
        (Function::Calcsize, 1) | (Function::Unpack, 2) | (Function::UnpackFrom, 2 | 3) | (Function::Pack, 1..)
    ) {
        return Err(ExcType::type_error("invalid argument count for struct function"));
    }
    let offset = match (function, values.get(2)) {
        (Function::UnpackFrom, Some(v)) => v.as_int(vm)?,
        _ => 0,
    };
    let format = values[0]
        .as_str(vm)
        .ok_or_else(|| ExcType::type_error("expected a format string"))?
        .as_bytes();
    let little = match format.first() {
        Some(b'<') => true,
        Some(b'>' | b'!') => false,
        Some(b'=') => cfg!(target_endian = "little"),
        _ => return Err(ExcType::value_error("use an explicit standard layout: <, >, ! or =")),
    };
    let mut bytes = 0usize;
    let mut items = 0usize;
    fields(&format[1..], |code, n, width| {
        bytes = bytes.saturating_add(n.saturating_mul(width));
        if code != b'x' {
            items = items.saturating_add(n);
        }
    })?;
    // No buffer is longer than `isize::MAX`, and the size is also an `int`.
    let (Ok(_), Ok(size)) = (isize::try_from(bytes), i64::try_from(bytes)) else {
        return Err(ExcType::value_error("format too large"));
    };
    if function == Function::Calcsize {
        return Ok(Value::Int(size));
    }
    if function == Function::Pack {
        // The format text is borrowed from the interpreter that pack mutates.
        let layout = format[1..].to_vec();
        return pack(vm, &layout, little, bytes, items, &values[1..]);
    }
    let data = encode_input(&values[1], vm)?;
    // A negative offset counts back from the end of the buffer.
    let start = if offset < 0 {
        usize::try_from(offset.unsigned_abs())
            .ok()
            .and_then(|back| data.len().checked_sub(back))
    } else {
        usize::try_from(offset).ok()
    };
    let start = start.filter(|&start| {
        start <= data.len() && bytes <= data.len() - start && (function != Function::Unpack || data.len() == bytes)
    });
    let Some(start) = start else {
        return Err(ExcType::value_error("buffer length or offset does not match format"));
    };
    check_estimated_size(items.saturating_mul(size_of::<Value>()), &vm.heap.tracker)?;
    let mut out = TupleVec::with_capacity(items);
    let mut pos = start;
    // The first pass validated every count and the whole buffer range.
    fields(&format[1..], |code, n, width| {
        if code == b'x' {
            pos += n;
            return;
        }
        for _ in 0..n {
            let block = &data[pos..pos + width];
            pos += width;
            let mut word = [0u8; 8];
            word[..width].copy_from_slice(block);
            if !little {
                word[..width].reverse();
            }
            let bits = u64::from_le_bytes(word);
            out.push(match code {
                b'?' => Value::Bool(bits != 0),
                b'f' => Value::Float(f64::from(f32::from_le_bytes([word[0], word[1], word[2], word[3]]))),
                b'd' => Value::Float(f64::from_bits(bits)),
                b'b' | b'h' | b'i' | b'l' | b'q' => {
                    let shift = (8 - width) * 8;
                    Value::Int((bits << shift).cast_signed() >> shift)
                }
                _ => LongInt::value_from_u128(u128::from(bits), vm.heap),
            });
        }
    })?;
    Ok(allocate_tuple(out, vm.heap))
}

/// One scalar per value in format order. A value outside its field's range is
/// an error: no field wraps or truncates.
fn pack(
    vm: &mut VM<'_>,
    format: &[u8],
    little: bool,
    bytes: usize,
    items: usize,
    values: &[Value],
) -> RunResult<Value> {
    if values.len() != items {
        return Err(ExcType::value_error(format!(
            "pack expected {items} items for packing (got {})",
            values.len()
        )));
    }
    check_estimated_size(bytes, &vm.heap.tracker)?;
    // The format was validated by the caller's first pass.
    let mut layout = Vec::with_capacity(items);
    fields(format, |code, n, width| layout.push((code, n, width)))?;
    let mut out = Vec::with_capacity(bytes);
    let mut next = values.iter();
    for (code, n, width) in layout {
        if code == b'x' {
            out.resize(out.len() + n, 0);
            continue;
        }
        for _ in 0..n {
            let value = next.next().expect("item count matches the format");
            let bits = match code {
                b'?' => u64::from(value.py_bool(vm)?),
                b'f' | b'd' => {
                    let number = value
                        .py_float(vm)?
                        .ok_or_else(|| ExcType::type_error("required argument is not a float"))?;
                    if code == b'd' {
                        number.to_bits()
                    } else {
                        #[expect(clippy::cast_possible_truncation, reason = "the f format rounds to a C float")]
                        let single = number as f32;
                        if number.is_finite() && single.is_infinite() {
                            return Err(ExcType::value_error("float too large to pack with f format"));
                        }
                        u64::from(single.to_bits())
                    }
                }
                _ => {
                    let index = value.py_index(vm)?;
                    defer_drop!(index, vm);
                    let wide = match index {
                        Value::Int(n) => Some(i128::from(*n)),
                        Value::Bool(b) => Some(i128::from(*b)),
                        _ => index.as_long_int(vm).and_then(num_traits::ToPrimitive::to_i128),
                    };
                    let size = u32::try_from(width * 8).expect("a field is at most eight bytes");
                    let signed = code.is_ascii_lowercase();
                    let (low, high) = if signed {
                        (-(1i128 << (size - 1)), (1i128 << (size - 1)) - 1)
                    } else {
                        (0, (1i128 << size) - 1)
                    };
                    match wide {
                        Some(number) if (low..=high).contains(&number) => low_word(number),
                        _ => {
                            return Err(ExcType::value_error(format!(
                                "'{}' format requires {low} <= number <= {high}",
                                code as char
                            )));
                        }
                    }
                }
            };
            let word = bits.to_le_bytes();
            if little {
                out.extend_from_slice(&word[..width]);
            } else {
                out.extend(word[..width].iter().rev());
            }
        }
    }
    Ok(allocate_bytes(out, vm.heap))
}

/// The low eight bytes of a value in two's complement, the bits its field stores.
fn low_word(number: i128) -> u64 {
    let bytes = number.to_le_bytes();
    u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ])
}
