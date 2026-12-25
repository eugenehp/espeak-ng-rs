/* Exercises the eSpeak NG C API and prints a transcript. Built against the
 * real headers and linked once with the C libespeak-ng and once with
 * espeak-ng-rs's replacement, the two transcripts should agree.
 *
 *   cc tests/compat_test.c $(pkg-config --cflags espeak-ng) -L<dir> -lespeak-ng
 */
#include <espeak-ng/espeak_ng.h>
#include <espeak-ng/encoding.h> /* after espeak_ng.h, as the C header needs */
#include <espeak-ng/speak_lib.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>

static long total_samples;
static int calls, ended_with_null, terminated;
static char trace[4096];
static unsigned uids[8];

static int on_synth(short *wav, int n, espeak_EVENT *ev) {
    calls++;
    if (wav == NULL) ended_with_null = 1;
    else total_samples += n;
    for (; ev->type != espeakEVENT_LIST_TERMINATED; ev++) {
        char item[96];
        if (ev->type == espeakEVENT_MSG_TERMINATED) {
            if (terminated < 8) uids[terminated] = ev->unique_identifier;
            terminated++;
            snprintf(item, sizeof item, "T ");
        } else if (ev->type == espeakEVENT_WORD) {
            snprintf(item, sizeof item, "W%d@%d+%d ", ev->id.number, ev->text_position, ev->length);
        } else if (ev->type == espeakEVENT_MARK) {
            snprintf(item, sizeof item, "M(%s)@%d ", ev->id.name, ev->text_position);
        } else if (ev->type == espeakEVENT_SENTENCE || ev->type == espeakEVENT_END) {
            snprintf(item, sizeof item, "%c@%d ", ev->type == espeakEVENT_SENTENCE ? 'S' : 'E', ev->text_position);
        } else {
            snprintf(item, sizeof item, "X%d@%d ", ev->type, ev->text_position);
        }
        if (strlen(trace) + strlen(item) < sizeof trace) strcat(trace, item);
    }
    return 0;
}

static void reset(void) { total_samples = calls = ended_with_null = terminated = 0; trace[0] = 0; }

static void phonemes(const char *label, const void *text, int textmode, int mode) {
    const void *p = text;
    printf("%s:", label);
    while (p) {
        const char *ph = espeak_TextToPhonemes(&p, textmode, mode);
        printf(" [%s]", ph ? ph : "(null)");
    }
    printf("\n");
}

int main(void) {
    int rate = espeak_Initialize(AUDIO_OUTPUT_SYNCHRONOUS, 100, NULL, 0);
    printf("initialize: %d\n", rate);
    const char *data = NULL;
    printf("info: %s\n", espeak_Info(&data) && data ? "ok" : "missing");
    /* The C library needs a voice before translating anything. */
    printf("voice: %d\n", espeak_SetVoiceByName("en"));

    const char *text = "Hello world, this is a test. How are you?";
    phonemes("ipa", text, espeakCHARS_UTF8, espeakPHONEMES_IPA);
    phonemes("ascii", text, espeakCHARS_AUTO, 0);
    phonemes("sep", "Guten Tag", espeakCHARS_UTF8, ('_' << 8));
    phonemes("tie", "church", espeakCHARS_UTF8, espeakPHONEMES_IPA | espeakPHONEMES_TIE | (0x361 << 8));
    printf("voice de: %d\n", espeak_SetVoiceByName("de"));
    phonemes("de", "Schöne Grüße aus Köln.", espeakCHARS_UTF8, espeakPHONEMES_IPA);
    phonemes("de-wchar", L"Schöne Grüße.", espeakCHARS_WCHAR, espeakPHONEMES_IPA);
    printf("voice missing: %d\n", espeak_SetVoiceByName("no-such-voice"));
    printf("voice en: %d\n", espeak_SetVoiceByName("en"));

    espeak_SetSynthCallback(on_synth);
    reset();
    unsigned uid = 0;
    int r = espeak_Synth("Hello world. This is a test.", 0, 0, POS_CHARACTER, 0, espeakCHARS_AUTO, &uid, NULL);
    printf("synth: %d uid>0:%d calls>2:%d null-end:%d terminated:%d samples>10000:%d\n", r, uid > 0,
           calls > 2, ended_with_null, terminated, total_samples > 10000);
    printf("events: %s\n", trace);
    long normal = total_samples;

    printf("rate default/current: %d %d\n", espeak_GetParameter(espeakRATE, 0), espeak_GetParameter(espeakRATE, 1));
    espeak_SetParameter(espeakRATE, 300, 0);
    espeak_SetParameter(espeakPITCH, 10, 1);
    printf("rate/pitch now: %d %d\n", espeak_GetParameter(espeakRATE, 1), espeak_GetParameter(espeakPITCH, 1));
    reset();
    espeak_Synth("Hello world. This is a test.", 0, 0, POS_CHARACTER, 0, espeakCHARS_AUTO, NULL, NULL);
    printf("faster is shorter: %d\n", total_samples < normal * 3 / 4);
    espeak_SetParameter(espeakRATE, 175, 0);

    reset();
    espeak_Synth("<speak>One <mark name=\"m1\"/> two.</speak>", 0, 0, POS_CHARACTER, 0, espeakCHARS_UTF8 | espeakSSML, NULL, NULL);
    printf("ssml events: %s\n", trace);

    reset();
    espeak_Synth("one two three four", 0, 3, POS_WORD, 0, espeakCHARS_UTF8, NULL, NULL);
    printf("from word 3: %s\n", trace);

    const espeak_VOICE **all = espeak_ListVoices(NULL);
    int n = 0;
    while (all[n]) n++;
    printf("voices>100: %d\n", n > 100);
    espeak_VOICE spec = {0};
    spec.languages = "fr";
    const espeak_VOICE **fr = espeak_ListVoices(&spec);
    printf("fr first: %s (%s) lang=%s\n", fr[0] ? fr[0]->name : "-", fr[0] ? fr[0]->identifier : "-", fr[0] ? fr[0]->languages + 1 : "-");
    printf("by properties: %d\n", espeak_SetVoiceByProperties(&spec));
    espeak_VOICE *cur = espeak_GetCurrentVoice();
    printf("current: %s\n", cur ? cur->identifier : "-");

    char msg[128];
    espeak_ng_GetStatusCodeMessage(ENS_VOICE_NOT_FOUND, msg, sizeof msg);
    printf("status: %s\n", msg);
    printf("terminate: %d\n", espeak_Terminate());

    /* espeak_ng_* initialisation, asynchronous (retrieval) mode */
    espeak_ng_InitializePath(NULL);
    espeak_ng_ERROR_CONTEXT ctx = NULL;
    printf("ng init: %d\n", espeak_ng_Initialize(&ctx) == ENS_OK);
    printf("ng output: %d rate %d\n", espeak_ng_InitializeOutput((espeak_ng_OUTPUT_MODE)0, 0, NULL) == ENS_OK, espeak_ng_GetSampleRate());
    printf("ng voice: %d\n", espeak_ng_SetVoiceByName("en") == ENS_OK);
    espeak_SetSynthCallback(on_synth);
    reset();
    unsigned a = 0, b = 0;
    int s1 = espeak_ng_Synthesize("First message.", 0, 0, POS_CHARACTER, 0, espeakCHARS_UTF8, &a, NULL);
    int s2 = espeak_ng_Synthesize("Second message.", 0, 0, POS_CHARACTER, 0, espeakCHARS_UTF8, &b, NULL);
    printf("async synth status: %x %x\n", s1, s2);
    printf("sync: %d\n", espeak_ng_Synchronize() == ENS_OK);
    printf("async: terminated=%d in-order=%d samples>0=%d playing=%d\n", terminated,
           terminated == 2 && uids[0] == a && uids[1] == b, total_samples > 0, espeak_IsPlaying());
    reset();
    espeak_ng_Synthesize("A long message that will be cancelled before it can finish speaking all of its words.", 0, 0,
                         POS_CHARACTER, 0, espeakCHARS_UTF8, NULL, NULL);
    printf("cancel: %d\n", espeak_ng_Cancel() == ENS_OK);
    espeak_ng_Synchronize();
    printf("after cancel: playing=%d\n", espeak_IsPlaying());
    printf("ng terminate: %d\n", espeak_ng_Terminate() == ENS_OK);

    /* encoding.h */
    printf("encodings: %d %d %d\n", espeak_ng_EncodingFromName("UTF-8"), espeak_ng_EncodingFromName("ISO-8859-1"),
           espeak_ng_EncodingFromName("koi8-r"));
    espeak_ng_TEXT_DECODER *dec = create_text_decoder();
    text_decoder_decode_string(dec, "K\xf6ln", -1, ESPEAKNG_ENCODING_ISO_8859_1);
    printf("decode latin1:");
    while (!text_decoder_eof(dec)) printf(" %x", text_decoder_getc(dec));
    text_decoder_decode_string_auto(dec, "K\xc3\xb6ln", -1, ESPEAKNG_ENCODING_ISO_8859_1);
    printf(" | auto: %x", text_decoder_peekc(dec));
    text_decoder_getc(dec);
    printf(" rest=%s", (const char *)text_decoder_get_buffer(dec));
    while (!text_decoder_eof(dec)) printf(" %x", text_decoder_getc(dec));
    printf(" | end: %x\n", text_decoder_getc(dec));
    destroy_text_decoder(dec);
    return 0;
}
