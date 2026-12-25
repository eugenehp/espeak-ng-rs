//! `encoding.h`: eSpeak NG's text decoder API.

use std::ffi::{c_char, c_int, c_uint, c_void, CStr};

use espeak_ng::{DecodeMode, Encoding, TextDecoder};

use crate::{guard, wchar_t, ENS_OK, ENS_UNKNOWN_TEXT_ENCODING};

/// `espeak_ng_TEXT_DECODER`: the decoded text and how far it has been read.
/// C decodes lazily from the caller's buffer; decoding up front gives the same
/// characters without holding on to it.
pub struct espeak_ng_TEXT_DECODER {
    chars: Vec<u32>,
    pos: usize,
    /// The caller's buffer and each character's byte offset into it, for
    /// `text_decoder_get_buffer`.
    base: *const u8,
    offsets: Vec<usize>,
}

impl espeak_ng_TEXT_DECODER {
    fn reset(&mut self, base: *const u8) {
        self.chars.clear();
        self.offsets.clear();
        self.pos = 0;
        self.base = base;
    }

    fn push(&mut self, c: u32, offset: usize) {
        self.chars.push(c);
        self.offsets.push(offset);
    }
}

fn encoding(e: c_int) -> Option<Encoding> {
    let all = [
        Encoding::Unknown,
        Encoding::UsAscii,
        Encoding::Iso8859_1,
        Encoding::Iso8859_2,
        Encoding::Iso8859_3,
        Encoding::Iso8859_4,
        Encoding::Iso8859_5,
        Encoding::Iso8859_6,
        Encoding::Iso8859_7,
        Encoding::Iso8859_8,
        Encoding::Iso8859_9,
        Encoding::Iso8859_10,
        Encoding::Iso8859_11,
        Encoding::Iso8859_13,
        Encoding::Iso8859_14,
        Encoding::Iso8859_15,
        Encoding::Iso8859_16,
        Encoding::Koi8R,
        Encoding::Iscii,
        Encoding::Utf8,
        Encoding::Ucs2,
    ];
    all.get(usize::try_from(e).ok()?).copied().filter(|&e| e != Encoding::Unknown)
}

unsafe fn bytes<'a>(s: *const c_char, length: c_int) -> &'a [u8] {
    if s.is_null() {
        &[]
    } else if length < 0 {
        CStr::from_ptr(s).to_bytes()
    } else {
        std::slice::from_raw_parts(s.cast::<u8>(), length as usize)
    }
}

/// C hands back the terminating NUL of a NUL-terminated input as a last
/// character, and a space once the input is used up.
const PAST_END: u32 = 0x20;

unsafe fn decode_into(d: *mut espeak_ng_TEXT_DECODER, buf: &[u8], nul_terminated: bool, enc: c_int, mode: DecodeMode) -> c_uint {
    let Some(d) = d.as_mut() else { return ENS_UNKNOWN_TEXT_ENCODING };
    let Some(enc) = encoding(enc) else { return ENS_UNKNOWN_TEXT_ENCODING };
    match TextDecoder::new(buf, enc, mode) {
        Ok(mut t) => {
            d.reset(buf.as_ptr());
            loop {
                let offset = buf.len() - t.remaining().len();
                match t.next_codepoint() {
                    Some(c) => d.push(c, offset),
                    None => break,
                }
            }
            if nul_terminated {
                d.push(0, buf.len());
            }
            ENS_OK
        }
        Err(_) => ENS_UNKNOWN_TEXT_ENCODING,
    }
}

#[no_mangle]
pub unsafe extern "C" fn espeak_ng_EncodingFromName(name: *const c_char) -> c_int {
    guard(0, || {
        if name.is_null() {
            return 0;
        }
        Encoding::from_name(&CStr::from_ptr(name).to_string_lossy()) as c_int
    })
}

#[no_mangle]
pub extern "C" fn create_text_decoder() -> *mut espeak_ng_TEXT_DECODER {
    Box::into_raw(Box::new(espeak_ng_TEXT_DECODER {
        chars: Vec::new(),
        pos: 0,
        base: std::ptr::null(),
        offsets: Vec::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn destroy_text_decoder(decoder: *mut espeak_ng_TEXT_DECODER) {
    if !decoder.is_null() {
        drop(Box::from_raw(decoder));
    }
}

#[no_mangle]
pub unsafe extern "C" fn text_decoder_decode_string(
    decoder: *mut espeak_ng_TEXT_DECODER,
    string: *const c_char,
    length: c_int,
    encoding: c_int,
) -> c_uint {
    guard(ENS_UNKNOWN_TEXT_ENCODING, || decode_into(decoder, bytes(string, length), length < 0, encoding, DecodeMode::Strict))
}

#[no_mangle]
pub unsafe extern "C" fn text_decoder_decode_string_auto(
    decoder: *mut espeak_ng_TEXT_DECODER,
    string: *const c_char,
    length: c_int,
    encoding: c_int,
) -> c_uint {
    guard(ENS_UNKNOWN_TEXT_ENCODING, || decode_into(decoder, bytes(string, length), length < 0, encoding, DecodeMode::Auto))
}

#[no_mangle]
pub unsafe extern "C" fn text_decoder_decode_wstring(
    decoder: *mut espeak_ng_TEXT_DECODER,
    string: *const wchar_t,
    length: c_int,
) -> c_uint {
    guard(ENS_UNKNOWN_TEXT_ENCODING, || {
        let Some(d) = decoder.as_mut() else { return ENS_UNKNOWN_TEXT_ENCODING };
        d.reset(string.cast());
        if string.is_null() {
            return ENS_OK;
        }
        let mut i = 0;
        loop {
            if length >= 0 && i >= length as usize {
                break;
            }
            let c = *string.add(i);
            if length < 0 && c == 0 {
                d.push(0, i * std::mem::size_of::<wchar_t>());
                break;
            }
            d.push(c as u32, i * std::mem::size_of::<wchar_t>());
            i += 1;
        }
        ENS_OK
    })
}

#[no_mangle]
pub unsafe extern "C" fn text_decoder_decode_string_multibyte(
    decoder: *mut espeak_ng_TEXT_DECODER,
    input: *const c_void,
    encoding: c_int,
    flags: c_int,
) -> c_uint {
    match flags & 7 {
        // espeakCHARS_AUTO: UTF-8, falling back to `encoding` where it is not.
        0 => text_decoder_decode_string_auto(decoder, input.cast(), -1, encoding),
        1 => text_decoder_decode_string(decoder, input.cast(), -1, Encoding::Utf8 as c_int),
        2 => text_decoder_decode_string(decoder, input.cast(), -1, encoding),
        3 => text_decoder_decode_wstring(decoder, input.cast(), -1),
        _ => guard(ENS_UNKNOWN_TEXT_ENCODING, || {
            // espeakCHARS_16BIT: NUL-terminated 16-bit units.
            let Some(d) = decoder.as_mut() else { return ENS_UNKNOWN_TEXT_ENCODING };
            d.reset(input.cast());
            let mut p = input.cast::<u16>();
            let mut i = 0;
            while !p.is_null() && *p != 0 {
                d.push(u32::from(*p), i * 2);
                p = p.add(1);
                i += 1;
            }
            d.push(0, i * 2);
            ENS_OK
        }),
    }
}

#[no_mangle]
pub unsafe extern "C" fn text_decoder_eof(decoder: *mut espeak_ng_TEXT_DECODER) -> c_int {
    decoder.as_ref().map_or(1, |d| c_int::from(d.pos >= d.chars.len()))
}

/// The next character; a space once the input is used up.
#[no_mangle]
pub unsafe extern "C" fn text_decoder_getc(decoder: *mut espeak_ng_TEXT_DECODER) -> u32 {
    let Some(d) = decoder.as_mut() else { return PAST_END };
    let c = d.chars.get(d.pos).copied().unwrap_or(PAST_END);
    d.pos = (d.pos + 1).min(d.chars.len());
    c
}

/// The next character without consuming it; a space once the input is used up.
#[no_mangle]
pub unsafe extern "C" fn text_decoder_peekc(decoder: *mut espeak_ng_TEXT_DECODER) -> u32 {
    decoder.as_ref().and_then(|d| d.chars.get(d.pos).copied()).unwrap_or(PAST_END)
}

/// The caller's buffer at the next unread character, or NULL at the end.
#[no_mangle]
pub unsafe extern "C" fn text_decoder_get_buffer(decoder: *mut espeak_ng_TEXT_DECODER) -> *const c_void {
    let Some(d) = decoder.as_ref() else { return std::ptr::null() };
    match (d.offsets.get(d.pos), d.chars.get(d.pos)) {
        (Some(&off), Some(&c)) if c != 0 && !d.base.is_null() => d.base.add(off).cast(),
        _ => std::ptr::null(),
    }
}
