/*
 * Planned additions to native interface revision 1: agreed, not implemented.
 *
 * annotations-v1 (#607): a session's name, colour and note.
 *
 * client-v1.h declares exactly what the shipped client library implements,
 * and climon2-core's native layout test holds the library's declarations to
 * it. These declarations join client-v1.h, with the same names, values and
 * layouts, when the library implements them. Until then nothing ships them.
 *
 * Nothing here changes a revision-1 layout. Each new structure fits inside
 * the union it joins, so cm1_request and cm1_record keep their sizes, and
 * every tag is the next unused value of its list. When merged:
 *   - cm1_request.args gains the member `cm1_set_annotations set_annotations`;
 *   - cm1_record.data gains the member `cm1_annotations annotations`;
 *   - cm1_response.result reuses its existing `changed` member.
 * cm1_metadata is unchanged: annotations travel in their own record.
 */
#ifndef CLIMON2_CLIENT_V1_PLANNED_H
#define CLIMON2_CLIENT_V1_PLANNED_H

#include "client-v1.h"

#ifdef __cplusplus
extern "C" {
#endif

/* Request tag, after CM1_BREAK. */
#define CM1_SET_ANNOTATIONS UINT32_C(12)
/* Result tag, after CM1_BREAK_SENT; its active member is `changed`. */
#define CM1_ANNOTATIONS_RESULT UINT32_C(13)
/* Record tag, after CM1_DIAGNOSTIC. */
#define CM1_ANNOTATIONS UINT32_C(15)

/* cm1_set_annotations.fields bits. */
#define CM1_ANNOTATION_NAME UINT32_C(1)
#define CM1_ANNOTATION_COLOR UINT32_C(2)
#define CM1_ANNOTATION_NOTE UINT32_C(4)

/* Session colours. */
#define CM1_COLOR_NONE UINT32_C(0)
#define CM1_COLOR_RED UINT32_C(1)
#define CM1_COLOR_GREEN UINT32_C(2)
#define CM1_COLOR_YELLOW UINT32_C(3)
#define CM1_COLOR_BLUE UINT32_C(4)
#define CM1_COLOR_MAGENTA UINT32_C(5)
#define CM1_COLOR_CYAN UINT32_C(6)
#define CM1_COLOR_WHITE UINT32_C(7)
#define CM1_COLOR_BRIGHT_RED UINT32_C(8)
#define CM1_COLOR_BRIGHT_GREEN UINT32_C(9)
#define CM1_COLOR_BRIGHT_YELLOW UINT32_C(10)
#define CM1_COLOR_BRIGHT_BLUE UINT32_C(11)
#define CM1_COLOR_BRIGHT_MAGENTA UINT32_C(12)
#define CM1_COLOR_BRIGHT_CYAN UINT32_C(13)
#define CM1_COLOR_BRIGHT_WHITE UINT32_C(14)

/* The current annotations: CM1_ANNOTATIONS record data. */
typedef struct {
    uint32_t color;
    uint32_t reserved;
    cm1_optional_text name;
    cm1_optional_text note;
} cm1_annotations;

/* CM1_SET_ANNOTATIONS request arguments. An empty name or note clears it. */
typedef struct {
    uint32_t fields;
    uint32_t color;
    cm1_bytes name;
    cm1_bytes note;
} cm1_set_annotations;

#ifdef __cplusplus
}
#endif
#endif
