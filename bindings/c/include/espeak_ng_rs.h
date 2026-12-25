/*
 * espeak_ng_rs.h - C API for espeak-ng-rs, the pure-Rust eSpeak NG.
 *
 * Link against libespeak_ng_rs (shared or static). Every symbol is prefixed
 * `espeak_rs_`, so it can sit next to the C libespeak-ng without clashing.
 *
 * Conventions:
 *   - Calls that can fail return an EspeakRsStatus (or NULL); the message is
 *     then in espeak_rs_last_error() on the same thread.
 *   - Strings are UTF-8 and NUL-terminated. Text offsets are byte offsets.
 *   - Release what the library allocates with the matching espeak_rs_*_free,
 *     never free().
 *   - An engine may be used from any thread, but not from two at once.
 *
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */
#ifndef ESPEAK_NG_RS_H
#define ESPEAK_NG_RS_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef enum EspeakRsStatus {
    ESPEAK_RS_STATUS_OK = 0,
    ESPEAK_RS_STATUS_INVALID_ARGUMENT = 1, /* NULL pointer, bad UTF-8, bad value */
    ESPEAK_RS_STATUS_VOICE_NOT_FOUND = 2,  /* no data for the voice/language */
    ESPEAK_RS_STATUS_DATA_PATH = 3,        /* data directory missing or incomplete */
    ESPEAK_RS_STATUS_IO = 4,               /* reading a data file failed */
    ESPEAK_RS_STATUS_INVALID_DATA = 5,     /* a data file is corrupt */
    ESPEAK_RS_STATUS_OTHER = 6,
    ESPEAK_RS_STATUS_PANIC = 7,            /* a bug in the library */
    ESPEAK_RS_STATUS_STOPPED = 8           /* the streaming callback stopped it */
} EspeakRsStatus;

/* Speech parameters, numbered as C eSpeak NG's espeak_PARAMETER. */
#define ESPEAK_RS_RATE           1  /* words per minute, 80-450, default 175 */
#define ESPEAK_RS_VOLUME         2  /* 0-200, default 100 */
#define ESPEAK_RS_PITCH          3  /* 0-100, default 50 */
#define ESPEAK_RS_RANGE          4  /* 0-100, default 50 */
#define ESPEAK_RS_PUNCTUATION    5
#define ESPEAK_RS_CAPITALS       6
#define ESPEAK_RS_WORDGAP        7  /* units of 10 ms */
#define ESPEAK_RS_SSML_BREAK_MUL 10 /* percent */

typedef struct EspeakRsEngine EspeakRsEngine;

typedef struct EspeakRsWordEvent {
    uint32_t index;        /* index of the word in the utterance */
    size_t byte_offset;    /* of the word in the input text */
    size_t byte_len;
    size_t start_sample;   /* first sample of the word */
    size_t end_sample;     /* first sample after it */
    uint32_t start_ms;
    uint32_t end_ms;
} EspeakRsWordEvent;

typedef struct EspeakRsVoice {
    char *name;            /* e.g. "English (America)" */
    char *language;        /* e.g. "en-us": pass to espeak_rs_engine_new */
    char *identifier;      /* e.g. "gmw/en-US", below lang/ */
    char gender;           /* 'M', 'F' or 0 */
    uint8_t age;           /* 0 when unspecified */
} EspeakRsVoice;

/* Called with each chunk of audio as it is rendered; return non-zero to stop.
 * `samples` is only valid during the call. */
typedef int (*EspeakRsChunkCallback)(const int16_t *samples, size_t len, int is_final, void *user);

/* ---- Library ------------------------------------------------------------ */

/* The version, e.g. "0.4.0". Static. */
const char *espeak_rs_version(void);

/* The message of the last failed call on this thread ("" if none). Valid
 * until the next failing call on this thread. */
const char *espeak_rs_last_error(void);

/* 1 if built with the bundled data (then data_dir may always be NULL). */
int espeak_rs_has_bundled_data(void);

/* Serve `bytes` (copied) as the data file at `path`, ahead of the disk. */
EspeakRsStatus espeak_rs_add_data_file(const char *path, const uint8_t *bytes, size_t len);

/* ---- Engine ------------------------------------------------------------- */

/* An engine for `lang` ("en", "en-us", "de", "en+f3", ...). `data_dir` NULL
 * means the bundled data, or else ESPEAK_DATA_PATH / the system install.
 * NULL on failure. */
EspeakRsEngine *espeak_rs_engine_new(const char *lang, const char *data_dir);
void espeak_rs_engine_free(EspeakRsEngine *engine);

EspeakRsStatus espeak_rs_set_voice(EspeakRsEngine *engine, const char *lang);

/* Voice presets: "default" (eSpeak NG's own voice), "natural", "clear",
 * "warm", "female" — a voice variant, rate, intonation and word gap chosen
 * together. Parameters set afterwards still apply. */
EspeakRsStatus espeak_rs_set_preset(EspeakRsEngine *engine, const char *name);
EspeakRsStatus espeak_rs_set_parameter(EspeakRsEngine *engine, int param, int value);
/* -1 for an unknown parameter or a NULL engine. */
int espeak_rs_get_parameter(const EspeakRsEngine *engine, int param);
uint32_t espeak_rs_sample_rate(const EspeakRsEngine *engine);

/* IPA for `text`; release with espeak_rs_string_free. NULL on failure. */
char *espeak_rs_text_to_phonemes(const EspeakRsEngine *engine, const char *text);

/* 16-bit mono PCM for `text`; release *samples with espeak_rs_samples_free.
 * sample_rate may be NULL. */
EspeakRsStatus espeak_rs_synth(const EspeakRsEngine *engine, const char *text,
                               int16_t **samples, size_t *len, uint32_t *sample_rate);

/* As espeak_rs_synth, plus one event per spoken word; release *events with
 * espeak_rs_word_events_free. */
EspeakRsStatus espeak_rs_synth_with_word_events(const EspeakRsEngine *engine, const char *text,
                                                int16_t **samples, size_t *len,
                                                uint32_t *sample_rate,
                                                EspeakRsWordEvent **events, size_t *n_events);

/* Calls `callback` with each chunk as soon as it is rendered. */
EspeakRsStatus espeak_rs_synth_streaming(const EspeakRsEngine *engine, const char *text,
                                         EspeakRsChunkCallback callback, void *user);

/* ---- Voices ------------------------------------------------------------- */

/* The voices under `data_dir` (NULL for the default); release with
 * espeak_rs_voices_free. */
EspeakRsStatus espeak_rs_list_voices(const char *data_dir, EspeakRsVoice **voices,
                                     size_t *n_voices);

/* ---- Freeing (NULL is ignored) ------------------------------------------ */

void espeak_rs_string_free(char *s);
void espeak_rs_samples_free(int16_t *samples, size_t len);
void espeak_rs_word_events_free(EspeakRsWordEvent *events, size_t n);
void espeak_rs_voices_free(EspeakRsVoice *voices, size_t n);

#ifdef __cplusplus
}
#endif

#endif /* ESPEAK_NG_RS_H */
