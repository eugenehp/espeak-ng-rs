// The C side of the streaming callback: casts away the const the Go export
// cannot spell. A separate file because a cgo preamble that sits next to
// //export directives may only declare, not define.
#include "espeak_ng_rs.h"
#include "_cgo_export.h"

int espeakGoChunkTrampoline(const int16_t *samples, size_t len, int is_final, void *user) {
    return espeakGoChunk((int16_t *)samples, len, is_final, user);
}
