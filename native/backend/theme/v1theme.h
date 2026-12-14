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

typedef struct Rgba_g Rgba_g;
struct Rgba_g {
    uint8_t r_g;
    uint8_t g_g;
    uint8_t b_g;
    uint8_t a_g;
};

typedef struct { uint8_t *data; int64_t len; } sl_u8;

typedef struct Bucket_g Bucket_g;
struct Bucket_g {
    uint32_t count_g;
    uint64_t sr_g;
    uint64_t sg_g;
    uint64_t sb_g;
};

typedef struct { Bucket_g e[4096]; } a4096_Bucket_g;

typedef struct Hsl_g Hsl_g;
struct Hsl_g {
    float h_g;
    float s_g;
    float l_g;
};

typedef struct Hsv_g Hsv_g;
struct Hsv_g {
    float h_g;
    float s_g;
    float v_g;
};

#pragma pack(pop)

#ifdef __cplusplus
extern "C" {
#endif
void goose_init(int argc, char **argv);
void goose_exit(void);
gs_u32 v1_interesting_color(sl_u8 gs_export_arg0, gs_u32 gs_export_arg1, gs_u32 gs_export_arg2);
gs_f32 v1_luminance(uint8_t gs_export_arg0_2, uint8_t gs_export_arg1_2, uint8_t gs_export_arg2_2);
gs_u32 v1_hsl_to_rgb(gs_f32 gs_export_arg0_3, gs_f32 gs_export_arg1_3, gs_f32 gs_export_arg2_3);
gs_u32 v1_rgb_to_hsv_packed(uint8_t gs_export_arg0_4, uint8_t gs_export_arg1_4, uint8_t gs_export_arg2_4);
#ifdef __cplusplus
}
#endif
