#pragma once
#include <stdint.h>
#if (defined(__GNUC__) || defined(__clang__)) && !defined(__TINYC__)
#define GS_ALIGN1 __attribute__((aligned(1)))
#else
#define GS_ALIGN1
#endif
typedef int16_t gs_i16 GS_ALIGN1;
typedef int32_t gs_i32 GS_ALIGN1;
typedef int64_t gs_i64 GS_ALIGN1;
typedef uint16_t gs_u16 GS_ALIGN1;
typedef uint32_t gs_u32 GS_ALIGN1;
typedef uint64_t gs_u64 GS_ALIGN1;
typedef float gs_f32 GS_ALIGN1;
typedef double gs_f64 GS_ALIGN1;
typedef struct gs_stack gs_stack;
#pragma pack(push, 1)
typedef struct { uint8_t *base; int64_t len; } gs_rhdr;
typedef struct { gs_rhdr *hdr; gs_stack *stk; } gs_rref;
typedef struct { gs_rhdr *hdr; gs_stack *stk; gs_rhdr *fl; gs_stack *flstk; } gs_pref;

typedef struct { uint8_t *data; int64_t len; } sl_u8;

typedef struct Want_g Want_g;
enum {
    Want_g_Full_g_k = 0,
    Want_g_Range_g_k = 1,
};

typedef struct Want_g_Range_p Want_g_Range_p;
struct Want_g_Range_p {
    uint64_t start_g;
    uint8_t has_end_g;
    uint64_t end_g;
};

struct Want_g {
    uint8_t tag;
    union {
        Want_g_Range_p v_Range_g;
    } u;
};

typedef struct Want_g_Full_p Want_g_Full_p;
struct Want_g_Full_p {
    uint8_t gs_empty;
};

typedef struct V1RangeResult_g V1RangeResult_g;
struct V1RangeResult_g {
    uint64_t kind_g;
    uint64_t start_g;
    uint64_t has_end_g;
    uint64_t end_g;
};

typedef struct V1WindowResult_g V1WindowResult_g;
struct V1WindowResult_g {
    uint64_t ok_g;
    uint64_t start_g;
    uint64_t end_g;
};

typedef struct V1ContentRangeResult_g V1ContentRangeResult_g;
struct V1ContentRangeResult_g {
    uint64_t ok_g;
    uint64_t first_g;
    uint64_t last_g;
    uint64_t total_g;
};

#pragma pack(pop)

#ifdef __cplusplus
extern "C" {
#endif
void goose_init(int argc, char **argv);
void goose_exit(void);
V1RangeResult_g v1_parse_range(sl_u8 gs_export_arg0);
V1WindowResult_g v1_resolve_window(gs_u64 gs_export_arg0_2, gs_u64 gs_export_arg1, gs_u64 gs_export_arg2, gs_u64 gs_export_arg3, gs_u64 gs_export_arg4);
V1ContentRangeResult_g v1_parse_content_range(sl_u8 gs_export_arg0_3);
gs_i64 v1_total_from_content_range(sl_u8 gs_export_arg0_4);
#ifdef __cplusplus
}
#endif
