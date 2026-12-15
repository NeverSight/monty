//! In-memory scalar data formats and ASCII constants for offline calculations.
use crate::{
    args::ArgValues,
    bytecode::VM,
    defer_drop,
    exception_private::{ExcType, ExcTypeExt, RunResult},
    intern::StaticStrings as S,
    modules::{ModuleFunctions, base64::encode_input},
    resource_checks::check_estimated_size,
    types::{LongInt, Module, TupleVec, allocate_string, allocate_tuple},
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
    Unpack,
    UnpackFrom,
}

pub(super) fn structure(vm: &mut VM<'_>) -> Module {
    let mut module = Module::new(S::Struct, vm.interns);
    for (key, function) in [
        (S::Calcsize, Function::Calcsize),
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
        (Function::Calcsize, 1) | (Function::Unpack, 2) | (Function::UnpackFrom, 2 | 3)
    ) {
        return Err(ExcType::type_error("invalid argument count for struct function"));
    }
    let offset = if let Some(v) = values.get(2) { v.as_int(vm)? } else { 0 };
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
    if bytes > isize::MAX as usize {
        return Err(ExcType::value_error("format too large"));
    }
    if function == Function::Calcsize {
        return Ok(Value::Int(bytes as i64));
    }
    let data = encode_input(&values[1], vm)?;
    let start = if offset < 0 { data.len() as i64 + offset } else { offset };
    if start < 0
        || start as u64 > data.len() as u64
        || bytes > data.len() - start as usize
        || (function == Function::Unpack && data.len() != bytes)
    {
        return Err(ExcType::value_error("buffer length or offset does not match format"));
    }
    check_estimated_size(items.saturating_mul(size_of::<Value>()), &vm.heap.tracker)?;
    let mut out = TupleVec::with_capacity(items);
    let mut pos = start as usize;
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
                b'f' => Value::Float(f32::from_bits(bits as u32) as f64),
                b'd' => Value::Float(f64::from_bits(bits)),
                b'b' | b'h' | b'i' | b'l' | b'q' => {
                    let shift = (8 - width) * 8;
                    Value::Int(((bits << shift) as i64) >> shift)
                }
                _ => LongInt::value_from_u128(u128::from(bits), vm.heap),
            });
        }
    })?;
    Ok(allocate_tuple(out, vm.heap))
}
