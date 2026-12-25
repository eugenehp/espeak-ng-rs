/* Exercises the whole C API; exits non-zero on the first failure.
 *
 *   cargo build --release -p espeak-ng-ffi   (from bindings/)
 *   cc -Iinclude examples/smoke.c -L../target/release -lespeak_ng_rs -o smoke
 */
#include <stdio.h>
#include <string.h>

#include "espeak_ng_rs.h"

#define CHECK(cond)                                                              \
    do {                                                                         \
        if (!(cond)) {                                                           \
            fprintf(stderr, "%s:%d: %s failed: %s\n", __FILE__, __LINE__, #cond, \
                    espeak_rs_last_error());                                     \
            return 1;                                                            \
        }                                                                        \
    } while (0)

static int on_chunk(const int16_t *samples, size_t len, int is_final, void *user) {
    (void)samples;
    (void)is_final;
    *(size_t *)user += len;
    return 0;
}

int main(void) {
    printf("espeak-ng-rs %s (bundled data: %d)\n", espeak_rs_version(),
           espeak_rs_has_bundled_data());

    EspeakRsEngine *engine = espeak_rs_engine_new("en", NULL);
    CHECK(engine != NULL);

    char *ipa = espeak_rs_text_to_phonemes(engine, "hello world");
    CHECK(ipa != NULL);
    printf("ipa: %s\n", ipa);
    CHECK(strcmp(ipa, "həlˈəʊ wˈɜːld") == 0);
    espeak_rs_string_free(ipa);

    CHECK(espeak_rs_set_parameter(engine, ESPEAK_RS_RATE, 200) == ESPEAK_RS_STATUS_OK);
    CHECK(espeak_rs_get_parameter(engine, ESPEAK_RS_RATE) == 200);
    CHECK(espeak_rs_set_parameter(engine, 999, 1) == ESPEAK_RS_STATUS_INVALID_ARGUMENT);

    int16_t *samples = NULL;
    size_t len = 0;
    uint32_t rate = 0;
    CHECK(espeak_rs_synth(engine, "Hello world.", &samples, &len, &rate) == ESPEAK_RS_STATUS_OK);
    printf("synth: %u samples at %u Hz\n", (unsigned)len, rate);
    CHECK(len > 0 && rate == 22050);

    size_t streamed = 0;
    CHECK(espeak_rs_synth_streaming(engine, "Hello world.", on_chunk, &streamed) ==
          ESPEAK_RS_STATUS_OK);
    CHECK(streamed == len);
    espeak_rs_samples_free(samples, len);

    EspeakRsWordEvent *events = NULL;
    size_t n_events = 0;
    const char *text = "The quick brown fox.";
    CHECK(espeak_rs_synth_with_word_events(engine, text, &samples, &len, NULL, &events,
                                           &n_events) == ESPEAK_RS_STATUS_OK);
    CHECK(n_events == 4);
    for (size_t i = 0; i < n_events; i++)
        printf("word %u: %.*s %u-%u ms\n", events[i].index, (int)events[i].byte_len,
               text + events[i].byte_offset, events[i].start_ms, events[i].end_ms);
    espeak_rs_word_events_free(events, n_events);
    espeak_rs_samples_free(samples, len);

    /* Voice presets. */
    int16_t *plain = NULL, *natural = NULL;
    size_t plain_len = 0, natural_len = 0;
    CHECK(espeak_rs_set_parameter(engine, ESPEAK_RS_RATE, 175) == ESPEAK_RS_STATUS_OK);
    CHECK(espeak_rs_synth(engine, "Hello world.", &plain, &plain_len, NULL) == ESPEAK_RS_STATUS_OK);
    CHECK(espeak_rs_set_preset(engine, "natural") == ESPEAK_RS_STATUS_OK);
    CHECK(espeak_rs_get_parameter(engine, ESPEAK_RS_RATE) == 165);
    CHECK(espeak_rs_synth(engine, "Hello world.", &natural, &natural_len, NULL) == ESPEAK_RS_STATUS_OK);
    CHECK(plain_len != natural_len || memcmp(plain, natural, plain_len * 2) != 0);
    CHECK(espeak_rs_set_preset(engine, "robot") == ESPEAK_RS_STATUS_INVALID_ARGUMENT);
    CHECK(espeak_rs_set_preset(engine, "default") == ESPEAK_RS_STATUS_OK);
    CHECK(espeak_rs_get_parameter(engine, ESPEAK_RS_RATE) == 175);
    espeak_rs_samples_free(plain, plain_len);
    espeak_rs_samples_free(natural, natural_len);

    CHECK(espeak_rs_set_voice(engine, "de") == ESPEAK_RS_STATUS_OK);
    ipa = espeak_rs_text_to_phonemes(engine, "schön");
    CHECK(ipa != NULL);
    printf("de: %s\n", ipa);
    espeak_rs_string_free(ipa);
    espeak_rs_engine_free(engine);

    /* A missing data directory is reported, with a message. */
    CHECK(espeak_rs_engine_new("en", "/no/such/dir") == NULL);
    CHECK(strstr(espeak_rs_last_error(), "/no/such/dir") != NULL);

    EspeakRsVoice *voices = NULL;
    size_t n_voices = 0;
    CHECK(espeak_rs_list_voices(NULL, &voices, &n_voices) == ESPEAK_RS_STATUS_OK);
    printf("voices: %u, first %s (%s)\n", (unsigned)n_voices, voices[0].language, voices[0].name);
    CHECK(n_voices > 100);
    espeak_rs_voices_free(voices, n_voices);

    puts("ok");
    return 0;
}
