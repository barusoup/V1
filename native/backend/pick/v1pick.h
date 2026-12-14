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

typedef struct { gs_u32 *data; int64_t len; } sl_u32;

typedef struct { gs_u64 *data; int64_t len; } sl_u64;

typedef struct { gs_i32 *data; int64_t len; } sl_i32;

typedef struct Fmt_g Fmt_g;
typedef struct { Fmt_g *data; int64_t len; } sl_Fmt_g;

struct Fmt_g {
    uint32_t itag_g;
    uint64_t bitrate_g;
    int32_t channels_g;
    int32_t quality_g;
    uint8_t codec_opus_g;
    uint8_t codec_mp4a_g;
    uint8_t is_audio_g;
    int32_t default_lang_g;
};

typedef struct { uint8_t *data; int64_t len; } sl_u8;

#pragma pack(pop)

#ifdef __cplusplus
extern "C" {
#endif
void goose_init(int argc, char **argv);
void goose_exit(void);
gs_i32 v1_pick_audio(gs_i32 gs_export_arg0, sl_u32 gs_export_arg1, sl_u64 gs_export_arg2, sl_i32 gs_export_arg3, sl_i32 gs_export_arg4, sl_u32 gs_export_arg5, uint8_t gs_export_arg6);
#ifdef __cplusplus
}
#endif
