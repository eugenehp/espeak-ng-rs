/*
 * encoding.h - eSpeak NG's text decoder API, as implemented by espeak-ng-rs's
 * drop-in libespeak-ng. Written for espeak-ng-rs from the published ABI.
 *
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */
#ifndef ESPEAK_NG_ENCODING_H
#define ESPEAK_NG_ENCODING_H

#include <stdint.h>
#include <espeak-ng/espeak_ng.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef enum {
	ESPEAKNG_ENCODING_UNKNOWN,
	ESPEAKNG_ENCODING_US_ASCII,
	ESPEAKNG_ENCODING_ISO_8859_1,
	ESPEAKNG_ENCODING_ISO_8859_2,
	ESPEAKNG_ENCODING_ISO_8859_3,
	ESPEAKNG_ENCODING_ISO_8859_4,
	ESPEAKNG_ENCODING_ISO_8859_5,
	ESPEAKNG_ENCODING_ISO_8859_6,
	ESPEAKNG_ENCODING_ISO_8859_7,
	ESPEAKNG_ENCODING_ISO_8859_8,
	ESPEAKNG_ENCODING_ISO_8859_9,
	ESPEAKNG_ENCODING_ISO_8859_10,
	ESPEAKNG_ENCODING_ISO_8859_11,
	ESPEAKNG_ENCODING_ISO_8859_13,
	ESPEAKNG_ENCODING_ISO_8859_14,
	ESPEAKNG_ENCODING_ISO_8859_15,
	ESPEAKNG_ENCODING_ISO_8859_16,
	ESPEAKNG_ENCODING_KOI8_R,
	ESPEAKNG_ENCODING_ISCII,
	ESPEAKNG_ENCODING_UTF_8,
	ESPEAKNG_ENCODING_ISO_10646_UCS_2
} espeak_ng_ENCODING;

/* An encoding from its IANA name or alias; ESPEAKNG_ENCODING_UNKNOWN if none. */
ESPEAK_NG_API espeak_ng_ENCODING espeak_ng_EncodingFromName(const char *encoding);

typedef struct espeak_ng_TEXT_DECODER_ espeak_ng_TEXT_DECODER;

ESPEAK_NG_API espeak_ng_TEXT_DECODER *create_text_decoder(void);
ESPEAK_NG_API void destroy_text_decoder(espeak_ng_TEXT_DECODER *decoder);
/* length -1: NUL-terminated. */
ESPEAK_NG_API espeak_ng_STATUS text_decoder_decode_string(espeak_ng_TEXT_DECODER *decoder, const char *string,
                                                          int length, espeak_ng_ENCODING encoding);
/* UTF-8, falling back to `encoding` where the text is not valid UTF-8. */
ESPEAK_NG_API espeak_ng_STATUS text_decoder_decode_string_auto(espeak_ng_TEXT_DECODER *decoder, const char *string,
                                                               int length, espeak_ng_ENCODING encoding);
ESPEAK_NG_API espeak_ng_STATUS text_decoder_decode_wstring(espeak_ng_TEXT_DECODER *decoder, const wchar_t *string,
                                                           int length);
/* flags: espeakCHARS_*. */
ESPEAK_NG_API espeak_ng_STATUS text_decoder_decode_string_multibyte(espeak_ng_TEXT_DECODER *decoder,
                                                                    const void *input,
                                                                    espeak_ng_ENCODING encoding, int flags);
ESPEAK_NG_API int text_decoder_eof(espeak_ng_TEXT_DECODER *decoder);
/* A NUL-terminated input ends with its NUL; past the end, a space (0x20). */
ESPEAK_NG_API uint32_t text_decoder_getc(espeak_ng_TEXT_DECODER *decoder);
ESPEAK_NG_API uint32_t text_decoder_peekc(espeak_ng_TEXT_DECODER *decoder);
/* The input at the next unread character, or NULL at the end. */
ESPEAK_NG_API const void *text_decoder_get_buffer(espeak_ng_TEXT_DECODER *decoder);

#ifdef __cplusplus
}
#endif

#endif /* ESPEAK_NG_ENCODING_H */
