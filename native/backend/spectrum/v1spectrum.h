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

typedef struct V1Bands_g V1Bands_g;
typedef struct { float e[36]; } a36_f32;

struct V1Bands_g {
    a36_f32 v_g;
};

typedef struct { gs_f32 *data; int64_t len; } sl_f32;

typedef struct Spectrum_g Spectrum_g;
typedef Spectrum_g *r_Spectrum_g GS_ALIGN1;
typedef struct { float e[4096]; } a4096_f32;

typedef struct { int64_t e[4096]; } a4096_i64;

typedef struct { float e[2048]; } a2048_f32;

struct Spectrum_g {
    a4096_f32 window_g;
    a4096_f32 re_g;
    a4096_f32 im_g;
    a4096_i64 reversed_g;
    a2048_f32 tw_re_g;
    a2048_f32 tw_im_g;
    a36_f32 levels_g;
    a4096_f32 samples_g;
};

typedef gs_u64 *r_u64 GS_ALIGN1;
typedef struct { uint8_t *data; int64_t len; } sl_u8;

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

typedef gs_i32 *r_i32 GS_ALIGN1;
typedef gs_i64 *r_i64 GS_ALIGN1;
#pragma pack(pop)

#ifdef __cplusplus
extern "C" {
#endif
void goose_init(int argc, char **argv);
void goose_exit(void);
V1Bands_g v1_spectrum_bands(sl_f32 gs_export_arg0, gs_u32 gs_export_arg1, V1Bands_g gs_export_arg2, gs_f32 gs_export_arg3);
#ifdef __cplusplus
}
#endif
