#include "client-v1.h"
#include "client-v1-planned.h"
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

/* Planned annotations-v1 additions (agreed, not implemented): they fit the
   unions they will join, so no revision-1 layout changes. */
_Static_assert(sizeof(cm1_annotations) == 56, "colour, then name and note");
_Static_assert(offsetof(cm1_annotations, name) == 8, "annotations field order");
_Static_assert(sizeof(cm1_set_annotations) == 40, "mask, colour, name, note");
_Static_assert(offsetof(cm1_set_annotations, name) == 8, "set field order");
_Static_assert(sizeof(cm1_set_annotations) <= sizeof(((cm1_request *)0)->args),
               "set annotations fits the request union");
_Static_assert(sizeof(cm1_annotations) <= sizeof(((cm1_record *)0)->data),
               "annotations fit the record union");
_Static_assert(sizeof(cm1_request) == 64 && sizeof(cm1_record) == 152,
               "request and record sizes unchanged");
_Static_assert(CM1_SET_ANNOTATIONS == CM1_BREAK + 1, "next request tag");
_Static_assert(CM1_ANNOTATIONS_RESULT == CM1_BREAK_SENT + 1, "next result tag");
_Static_assert(CM1_ANNOTATIONS == CM1_DIAGNOSTIC + 1, "next record tag");
_Static_assert(CM1_COLOR_NONE == 0 && CM1_COLOR_WHITE == 7 && CM1_COLOR_BRIGHT_WHITE == 14, "colours");
