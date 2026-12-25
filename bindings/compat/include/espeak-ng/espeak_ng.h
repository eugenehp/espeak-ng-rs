/*
 * espeak_ng.h - the eSpeak NG "espeak_ng_*" C API, as implemented by
 * espeak-ng-rs's drop-in libespeak-ng.
 *
 * Declares the same types, constants and functions as eSpeak NG's own
 * header. Written for espeak-ng-rs from the published ABI.
 *
 * SPDX-License-Identifier: MIT OR Apache-2.0
 */
#ifndef ESPEAK_NG_H
#define ESPEAK_NG_H

#include <espeak-ng/speak_lib.h>

#if defined(_WIN32) || defined(_WIN64)
#  ifdef LIBESPEAK_NG_EXPORT
#    define ESPEAK_NG_API __declspec(dllexport)
#  else
#    define ESPEAK_NG_API __declspec(dllimport)
#  endif
#else
#  define ESPEAK_NG_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

#define ESPEAKNG_DEFAULT_VOICE "en"

typedef enum {
	ENS_GROUP_MASK              = 0x70000000,
	ENS_GROUP_ERRNO             = 0x00000000, /* 0-255: errno values */
	ENS_GROUP_ESPEAK_NG         = 0x10000000,
	ENS_OK                      = 0,
	ENS_COMPILE_ERROR           = 0x100001FF,
	ENS_VERSION_MISMATCH        = 0x100002FF,
	ENS_FIFO_BUFFER_FULL        = 0x100003FF,
	ENS_NOT_INITIALIZED         = 0x100004FF,
	ENS_AUDIO_ERROR             = 0x100005FF,
	ENS_VOICE_NOT_FOUND         = 0x100006FF,
	ENS_MBROLA_NOT_FOUND        = 0x100007FF,
	ENS_MBROLA_VOICE_NOT_FOUND  = 0x100008FF,
	ENS_EVENT_BUFFER_FULL       = 0x100009FF,
	ENS_NOT_SUPPORTED           = 0x10000AFF,
	ENS_UNSUPPORTED_PHON_FORMAT = 0x10000BFF,
	ENS_NO_SPECT_FRAMES         = 0x10000CFF,
	ENS_EMPTY_PHONEME_MANIFEST  = 0x10000DFF,
	ENS_SPEECH_STOPPED          = 0x10000EFF,
	ENS_UNKNOWN_PHONEME_FEATURE = 0x10000FFF,
	ENS_UNKNOWN_TEXT_ENCODING   = 0x100010FF
} espeak_ng_STATUS;

typedef enum {
	ENOUTPUT_MODE_SYNCHRONOUS = 0x0001,
	ENOUTPUT_MODE_SPEAK_AUDIO = 0x0002 /* not available in espeak-ng-rs */
} espeak_ng_OUTPUT_MODE;

typedef enum {
	ENGENDER_UNKNOWN = 0,
	ENGENDER_MALE = 1,
	ENGENDER_FEMALE = 2,
	ENGENDER_NEUTRAL = 3
} espeak_ng_VOICE_GENDER;

typedef struct {
	void (*outputPhoSymbol)(char *pho_code, int pho_type);
	void (*outputSilence)(short echo_tail);
	void (*outputVoiced)(short sample);
	void (*outputUnvoiced)(short sample);
} espeak_ng_OUTPUT_HOOKS;

/* Always NULL in espeak-ng-rs. */
typedef struct espeak_ng_ERROR_CONTEXT_ *espeak_ng_ERROR_CONTEXT;

ESPEAK_NG_API void espeak_ng_ClearErrorContext(espeak_ng_ERROR_CONTEXT *context);
ESPEAK_NG_API void espeak_ng_GetStatusCodeMessage(espeak_ng_STATUS status, char *buffer, size_t length);
ESPEAK_NG_API void espeak_ng_PrintStatusCodeMessage(espeak_ng_STATUS status, FILE *out,
                                                    espeak_ng_ERROR_CONTEXT context);

ESPEAK_NG_API void espeak_ng_InitializePath(const char *path);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_Initialize(espeak_ng_ERROR_CONTEXT *context);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_InitializeOutput(espeak_ng_OUTPUT_MODE output_mode,
                                                          int buffer_length, const char *device);
ESPEAK_NG_API int espeak_ng_GetSampleRate(void);

ESPEAK_NG_API espeak_ng_STATUS espeak_ng_SetParameter(espeak_PARAMETER parameter, int value, int relative);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_SetPhonemeEvents(int enable, int ipa);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_SetPunctuationList(const wchar_t *punctlist);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_SetVoiceByName(const char *name);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_SetVoiceByFile(const char *filename);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_SetVoiceByProperties(espeak_VOICE *voice_selector);

ESPEAK_NG_API espeak_ng_STATUS espeak_ng_Synthesize(const void *text, size_t size, unsigned int position,
                                                    espeak_POSITION_TYPE position_type,
                                                    unsigned int end_position, unsigned int flags,
                                                    unsigned int *unique_identifier, void *user_data);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_SynthesizeMark(const void *text, size_t size, const char *index_mark,
                                                        unsigned int end_position, unsigned int flags,
                                                        unsigned int *unique_identifier, void *user_data);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_SpeakKeyName(const char *key_name);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_SpeakCharacter(wchar_t character);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_Cancel(void);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_Synchronize(void);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_Terminate(void);

/* The compilers report ENS_NOT_SUPPORTED in espeak-ng-rs. */
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_CompileDictionary(const char *dsource, const char *dict_name, FILE *log,
                                                           int flags, espeak_ng_ERROR_CONTEXT *context);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_CompileMbrolaVoice(const char *path, FILE *log,
                                                            espeak_ng_ERROR_CONTEXT *context);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_CompilePhonemeData(long rate, FILE *log, espeak_ng_ERROR_CONTEXT *context);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_CompileIntonation(FILE *log, espeak_ng_ERROR_CONTEXT *context);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_CompileIntonationPath(const char *source_path, const char *destination_path,
                                                               FILE *log, espeak_ng_ERROR_CONTEXT *context);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_CompilePhonemeDataPath(long rate, const char *source_path,
                                                                const char *destination_path, FILE *log,
                                                                espeak_ng_ERROR_CONTEXT *context);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_SetOutputHooks(espeak_ng_OUTPUT_HOOKS *hooks);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_SetConstF0(int f0);
ESPEAK_NG_API espeak_ng_STATUS espeak_ng_SetRandSeed(long seed);

#ifdef __cplusplus
}
#endif

#endif /* ESPEAK_NG_H */
