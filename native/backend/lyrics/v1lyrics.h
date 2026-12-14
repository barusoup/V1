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

typedef struct { double e[23]; } a23_f64;

typedef struct { uint64_t e[20]; } a20_u64;

typedef struct { uint64_t e[28]; } a28_u64;

typedef struct { uint64_t e[1392]; } a1392_u64;

typedef struct { uint8_t *data; int64_t len; } sl_u8;

typedef struct Source_g Source_g;
enum {
    Source_g_Boidu_g_k = 0,
    Source_g_Lrclib_g_k = 1,
};

struct Source_g {
    uint8_t tag;
};

typedef struct Lyrics_g Lyrics_g;
typedef struct BodyKind_g BodyKind_g;
enum {
    BodyKind_g_Synced_g_k = 0,
    BodyKind_g_Plain_g_k = 1,
    BodyKind_g_Instrumental_g_k = 2,
};

struct BodyKind_g {
    uint8_t tag;
};

struct Lyrics_g {
    Source_g source_g;
    BodyKind_g kind_g;
    gs_rhdr lines_g;
};

typedef struct TimedLine_g TimedLine_g;
typedef struct { TimedLine_g *data; int64_t len; } sl_TimedLine_g;

typedef struct { uint16_t len; uint8_t e[2048]; } l2048_u8;

struct TimedLine_g {
    uint64_t time_ms_g;
    int64_t text_len_g;
    l2048_u8 text_g;
};

typedef uint8_t *r_b GS_ALIGN1;
typedef gs_u64 *r_u64 GS_ALIGN1;
typedef struct { gs_u32 *data; int64_t len; } sl_u32;

typedef struct { gs_u64 *data; int64_t len; } sl_u64;

typedef struct LyricsState_g LyricsState_g;
struct LyricsState_g {
    uint8_t live_g;
    uint8_t has_g;
    int64_t source_g;
    int64_t kind_g;
    int64_t start_g;
    int64_t count_g;
};

typedef TimedLine_g *r_TimedLine_g GS_ALIGN1;
typedef struct { double e[1]; } a1_f64;

typedef gs_u32 *r_u32 GS_ALIGN1;
typedef gs_i32 *r_i32 GS_ALIGN1;
typedef struct ByteSet_g ByteSet_g;
typedef ByteSet_g *r_ByteSet_g GS_ALIGN1;
typedef struct { uint8_t e[256]; } a256_b;

typedef struct { uint8_t e[3]; } a3_u8;

typedef struct { uint8_t e[16]; } a16_u8;

struct ByteSet_g {
    a256_b members_g;
    uint8_t kind_g;
    uint8_t invert_g;
    a3_u8 bytes_g;
    a16_u8 lo_g;
    a16_u8 hi_g;
};

typedef gs_i64 *r_i64 GS_ALIGN1;
#pragma pack(pop)

#ifdef __cplusplus
extern "C" {
#endif
void goose_init(int argc, char **argv);
void goose_exit(void);
gs_i64 v1ly_new(void);
void v1ly_free(gs_i64 gs_export_arg0);
gs_i64 v1ly_load_lrc(gs_i64 gs_export_arg0_2, sl_u8 gs_export_arg1, gs_i64 gs_export_arg2);
gs_i64 v1ly_load_ttml(gs_i64 gs_export_arg0_3, sl_u8 gs_export_arg1_2, gs_i64 gs_export_arg2_2);
gs_i64 v1ly_load_lines(gs_i64 gs_export_arg0_4, sl_u64 gs_export_arg1_3, sl_u64 gs_export_arg2_3, sl_u8 gs_export_arg3, gs_i64 gs_export_arg4, gs_i64 gs_export_arg5);
gs_i64 v1ly_kind(gs_i64 gs_export_arg0_5);
gs_i64 v1ly_settles(gs_i64 gs_export_arg0_6);
gs_i64 v1ly_count(gs_i64 gs_export_arg0_7);
gs_i64 v1ly_line_time(gs_i64 gs_export_arg0_8, gs_i64 gs_export_arg1_4, r_u64 gs_export_arg2_4);
gs_i64 v1ly_line_text_len(gs_i64 gs_export_arg0_9, gs_i64 gs_export_arg1_5);
gs_i64 v1ly_line_text(gs_i64 gs_export_arg0_10, gs_i64 gs_export_arg1_6, sl_u8 gs_export_arg2_5, gs_i64 gs_export_arg3_2);
gs_i64 v1ly_active_line(gs_i64 gs_export_arg0_11, gs_u64 gs_export_arg1_7, r_u64 gs_export_arg2_6);
gs_i64 v1ly_source(gs_i64 gs_export_arg0_12);
#ifdef __cplusplus
}
#endif
