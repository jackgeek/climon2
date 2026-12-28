#include "client-v1.h"
#include <stddef.h>

_Static_assert(sizeof(void *) == 8, "revision 1 requires a 64-bit target");
_Static_assert(sizeof(cm1_guid) == 16, "canonical GUID bytes");
_Static_assert(sizeof(cm1_utc) == 24, "millisecond UTC without NUL");
_Static_assert(sizeof(cm1_bytes) == 16, "pointer followed by uint64 length");
_Static_assert(offsetof(cm1_bytes, length) == 8, "buffer field order");
_Static_assert(sizeof(cm1_authority) == 24, "three independent counters");
_Static_assert(offsetof(cm1_request, request_id) == 8, "request prefix");
_Static_assert(offsetof(cm1_request, args) == 16, "request union alignment");
_Static_assert(offsetof(cm1_record, generation) == 8, "delivery prefix");
_Static_assert(offsetof(cm1_record, data) == 16, "delivery union alignment");
_Static_assert(offsetof(cm1_interface, create) == 0, "function table prefix");
_Static_assert(sizeof(cm1_interface) == 11 * 8, "frozen function table");
_Static_assert(CM1_OPEN == 1 && CM1_BREAK == 11, "native request tags");
_Static_assert(CM1_RESPONSE == 1 && CM1_FINAL == 12, "native delivery tags");
_Static_assert(CM1_OK == 1 && CM1_INDETERMINATE == 4, "outcome tags");

/* annotations-v1 (#607) joined revision 1 without changing a layout: its
   structures fit the unions they joined. */
_Static_assert(sizeof(cm1_annotations) == 56, "colour, then name and note");
_Static_assert(offsetof(cm1_annotations, name) == 8, "annotations field order");
_Static_assert(sizeof(cm1_set_annotations) == 40, "mask, colour, name, note");
_Static_assert(offsetof(cm1_set_annotations, name) == 8, "set field order");
_Static_assert(sizeof(cm1_request) == 64 && sizeof(cm1_record) == 152,
               "request and record sizes unchanged");
_Static_assert(CM1_SET_ANNOTATIONS == CM1_BREAK + 1, "next request tag");
_Static_assert(CM1_ANNOTATIONS_RESULT == CM1_BREAK_SENT + 1, "next result tag");
_Static_assert(CM1_ANNOTATIONS == CM1_CLIPBOARD + 1, "next record tag");
_Static_assert(CM1_LAST_SCREEN_BEGIN == CM1_ANNOTATIONS + 1, "next record tag");
_Static_assert(CM1_COLOR_NONE == 0 && CM1_COLOR_BLACK == 1 && CM1_COLOR_BRIGHT_BLACK == 9 &&
               CM1_COLOR_BRIGHT_WHITE == 16, "colours");

/* clipboard-v1 as ADR 0023 rewrote it, before any release: a notice, a
   pull and its chunks, which fit the unions they are in. */
_Static_assert(sizeof(cm1_clipboard) == 40, "kind, number, size, bytes");
_Static_assert(offsetof(cm1_clipboard, bytes) == 24, "clipboard field order");
_Static_assert(sizeof(cm1_copy_result) == 24, "held, number, size");
_Static_assert(sizeof(cm1_response) == 104, "response size unchanged");
_Static_assert(CM1_PULL_CLIPBOARD == CM1_SET_ANNOTATIONS + 1, "next request tag");
_Static_assert(CM1_CLIPBOARD_RESULT == CM1_ANNOTATIONS_RESULT + 1, "next result tag");
_Static_assert(CM1_COPY_CHUNK == 3 && CM1_COPY_END == 4 && CM1_COPY_HELD == 5,
               "clipboard kinds");

/* yield-v1 (ADR 0019): Yield and Retake, their results and the retake grant
   reason, which fit the unions they joined. */
_Static_assert(sizeof(cm1_retake) == 16, "generation, then period");
_Static_assert(offsetof(cm1_retake, period) == 8, "retake field order");
_Static_assert(sizeof(cm1_request) == 64 && sizeof(cm1_response) == 104,
               "request and response sizes unchanged");
_Static_assert(CM1_YIELD == CM1_PULL_CLIPBOARD + 1 && CM1_RETAKE == CM1_YIELD + 1,
               "next request tags");
_Static_assert(CM1_YIELDED == CM1_CLIPBOARD_RESULT + 1 && CM1_RETAKEN == CM1_YIELDED + 1 &&
               CM1_RETAKE_DECLINED == CM1_RETAKEN + 1, "next result tags");
_Static_assert(CM1_RETAKE_CONTROL == CM1_SUCCESSOR + 1, "next grant reason");
