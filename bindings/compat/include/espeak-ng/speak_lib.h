/*
 * speak_lib.h - the eSpeak NG C API (revision 12), as implemented by
 * espeak-ng-rs's drop-in libespeak-ng.
 *
 * Declares the same types, constants and functions as eSpeak NG's own
 * header, so programs written for libespeak-ng compile unchanged. Written
 * for espeak-ng-rs from the published ABI; see bindings/compat/README.md for
 * how each call behaves here.
 *
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */
#ifndef SPEAK_LIB_H
#define SPEAK_LIB_H

#include <stddef.h>
#include <stdio.h>

#if defined(_WIN32) || defined(_WIN64)
#  ifdef LIBESPEAK_NG_EXPORT
#    define ESPEAK_API __declspec(dllexport)
#  else
#    define ESPEAK_API __declspec(dllimport)
#  endif
#else
#  define ESPEAK_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

#define ESPEAK_API_REVISION 12

#define espeakRATE_MINIMUM 80
#define espeakRATE_MAXIMUM 450
#define espeakRATE_NORMAL  175

/* ---- Events ------------------------------------------------------------- */

typedef enum {
	espeakEVENT_LIST_TERMINATED = 0, /* ends the list passed to the synth callback */
	espeakEVENT_WORD = 1,            /* start of a word */
	espeakEVENT_SENTENCE = 2,        /* start of a sentence */
	espeakEVENT_MARK = 3,            /* an SSML <mark> */
	espeakEVENT_PLAY = 4,            /* an SSML <audio> element */
	espeakEVENT_END = 5,             /* end of a sentence or clause */
	espeakEVENT_MSG_TERMINATED = 6,  /* end of a message */
	espeakEVENT_PHONEME = 7,         /* a phoneme */
	espeakEVENT_SAMPLERATE = 8       /* the sample rate (id.number) */
} espeak_EVENT_TYPE;

typedef struct {
	espeak_EVENT_TYPE type;
	unsigned int unique_identifier; /* the message's id, 0 for a key or character */
	int text_position;              /* characters from the start of the text, from 1 */
	int length;                     /* word length in characters (WORD events) */
	int audio_position;             /* milliseconds into the audio */
	int sample;                     /* sample offset into the audio */
	void *user_data;                /* as passed to espeak_Synth */
	union {
		int number;                 /* WORD and SENTENCE: the number; SAMPLERATE: the rate */
		const char *name;           /* MARK and PLAY: the name, UTF-8 */
		char string[8];             /* PHONEME: the phoneme name, UTF-8 */
	} id;
} espeak_EVENT;

typedef enum {
	POS_CHARACTER = 1,
	POS_WORD,
	POS_SENTENCE
} espeak_POSITION_TYPE;

typedef enum {
	AUDIO_OUTPUT_PLAYBACK,       /* not available in espeak-ng-rs: no sound card output */
	AUDIO_OUTPUT_RETRIEVAL,      /* queued; audio through the synth callback, from a worker thread */
	AUDIO_OUTPUT_SYNCHRONOUS,    /* espeak_Synth returns after the callback has had all the audio */
	AUDIO_OUTPUT_SYNCH_PLAYBACK  /* not available in espeak-ng-rs */
} espeak_AUDIO_OUTPUT;

typedef enum {
	EE_OK = 0,
	EE_INTERNAL_ERROR = -1,
	EE_BUFFER_FULL = 1,
	EE_NOT_FOUND = 2
} espeak_ERROR;

#define espeakINITIALIZE_PHONEME_EVENTS 0x0001
#define espeakINITIALIZE_PHONEME_IPA    0x0002
#define espeakINITIALIZE_DONT_EXIT      0x8000

/* Returns the sample rate (22050), or -1 if the data cannot be found. `path`
 * is the directory holding espeak-ng-data (or the data directory itself);
 * NULL means ESPEAK_DATA_PATH, then the data built into the library. */
ESPEAK_API int espeak_Initialize(espeak_AUDIO_OUTPUT output, int buflength, const char *path, int options);

/* wav is NULL on the last call of a message. Return 1 to stop. */
typedef int(t_espeak_callback)(short *wav, int numsamples, espeak_EVENT *events);
ESPEAK_API void espeak_SetSynthCallback(t_espeak_callback *SynthCallback);
ESPEAK_API void espeak_SetUriCallback(int (*UriCallback)(int, const char *, const char *));
ESPEAK_API void espeak_SetPhonemeCallback(int (*PhonemeCallback)(const char *));

/* ---- Synthesis ---------------------------------------------------------- */

#define espeakCHARS_AUTO    0
#define espeakCHARS_UTF8    1
#define espeakCHARS_8BIT    2
#define espeakCHARS_WCHAR   3
#define espeakCHARS_16BIT   4
#define espeakSSML          0x10
#define espeakPHONEMES      0x100
#define espeakENDPAUSE      0x1000
#define espeakKEEP_NAMEDATA 0x2000

ESPEAK_API espeak_ERROR espeak_Synth(const void *text, size_t size, unsigned int position,
                                     espeak_POSITION_TYPE position_type, unsigned int end_position,
                                     unsigned int flags, unsigned int *unique_identifier,
                                     void *user_data);
ESPEAK_API espeak_ERROR espeak_Synth_Mark(const void *text, size_t size, const char *index_mark,
                                          unsigned int end_position, unsigned int flags,
                                          unsigned int *unique_identifier, void *user_data);
ESPEAK_API espeak_ERROR espeak_Key(const char *key_name);
ESPEAK_API espeak_ERROR espeak_Char(wchar_t character);

/* ---- Parameters --------------------------------------------------------- */

typedef enum {
	espeakSILENCE = 0,
	espeakRATE = 1,
	espeakVOLUME = 2,
	espeakPITCH = 3,
	espeakRANGE = 4,
	espeakPUNCTUATION = 5,
	espeakCAPITALS = 6,
	espeakWORDGAP = 7,
	espeakOPTIONS = 8,
	espeakINTONATION = 9,
	espeakSSML_BREAK_MUL = 10,
	espeakRESERVED2 = 11,
	espeakEMPHASIS,
	espeakLINELENGTH,
	espeakVOICETYPE,
	N_SPEECH_PARAM
} espeak_PARAMETER;

typedef enum {
	espeakPUNCT_NONE = 0,
	espeakPUNCT_ALL = 1,
	espeakPUNCT_SOME = 2
} espeak_PUNCT_TYPE;

/* relative: the value is a percentage of the default (rate, volume, pitch, range). */
ESPEAK_API espeak_ERROR espeak_SetParameter(espeak_PARAMETER parameter, int value, int relative);
/* current: 0 for the default value, 1 for the current one. */
ESPEAK_API int espeak_GetParameter(espeak_PARAMETER parameter, int current);
ESPEAK_API espeak_ERROR espeak_SetPunctuationList(const wchar_t *punctlist);

/* ---- Phonemes ----------------------------------------------------------- */

#define espeakPHONEMES_SHOW   0x01
#define espeakPHONEMES_IPA    0x02
#define espeakPHONEMES_TRACE  0x08
#define espeakPHONEMES_MBROLA 0x10
#define espeakPHONEMES_TIE    0x80

ESPEAK_API void espeak_SetPhonemeTrace(int phonememode, FILE *stream);
/* The phonemes of the next clause of *textptr, which is advanced past it (NULL
 * at the end). phonememode: espeakPHONEMES_IPA, espeakPHONEMES_TIE, and a
 * separator or tie character in bits 8-23. The string is valid until the next
 * call. */
ESPEAK_API const char *espeak_TextToPhonemes(const void **textptr, int textmode, int phonememode);
ESPEAK_API void espeak_CompileDictionary(const char *path, FILE *log, int flags);

/* ---- Voices ------------------------------------------------------------- */

typedef struct {
	const char *name;       /* e.g. "English (America)" */
	const char *languages;  /* (priority byte, language, NUL)... NUL; or one language in a selector */
	const char *identifier; /* e.g. "gmw/en-US" */
	unsigned char gender;   /* 0 unknown, 1 male, 2 female */
	unsigned char age;      /* 0 when unspecified */
	unsigned char variant;  /* selector: which of the matches to take */
	unsigned char xx1;
	int score;
	void *spare;
} espeak_VOICE;

/* NULL-terminated; valid until the next call. */
ESPEAK_API const espeak_VOICE **espeak_ListVoices(espeak_VOICE *voice_spec);
ESPEAK_API espeak_ERROR espeak_SetVoiceByFile(const char *filename);
ESPEAK_API espeak_ERROR espeak_SetVoiceByName(const char *name);
ESPEAK_API espeak_ERROR espeak_SetVoiceByProperties(espeak_VOICE *voice_spec);
ESPEAK_API espeak_VOICE *espeak_GetCurrentVoice(void);

/* ---- Control ------------------------------------------------------------ */

ESPEAK_API espeak_ERROR espeak_Cancel(void);
ESPEAK_API int espeak_IsPlaying(void);
ESPEAK_API espeak_ERROR espeak_Synchronize(void);
ESPEAK_API espeak_ERROR espeak_Terminate(void);
ESPEAK_API const char *espeak_Info(const char **path_data);

#ifdef __cplusplus
}
#endif

#endif /* SPEAK_LIB_H */
