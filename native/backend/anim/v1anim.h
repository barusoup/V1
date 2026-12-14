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

typedef struct Anims_g Anims_g;
typedef struct dictionary_g_AnimKey_g_AnimSlot_g dictionary_g_AnimKey_g_AnimSlot_g;
struct dictionary_g_AnimKey_g_AnimSlot_g {
    int64_t count_g;
    gs_rhdr slots_g;
};

struct Anims_g {
    float dt_g;
    uint8_t moving_g;
    uint64_t frame_g;
    dictionary_g_AnimKey_g_AnimSlot_g slots_g;
};

typedef struct AnimKey_g AnimKey_g;
typedef struct { uint8_t *data; int64_t len; } sl_u8;

struct AnimKey_g {
    sl_u8 name_g;
    uint32_t index_g;
};

typedef struct V1AnimValue_g V1AnimValue_g;
struct V1AnimValue_g {
    uint64_t ok_g;
    float value_g;
};

typedef struct dictionary_slot_g_AnimKey_g_AnimSlot_g dictionary_slot_g_AnimKey_g_AnimSlot_g;
typedef struct AnimSlot_g AnimSlot_g;
struct AnimSlot_g {
    float x_g;
    float v_g;
    uint64_t seen_g;
};

struct dictionary_slot_g_AnimKey_g_AnimSlot_g {
    AnimKey_g key_g;
    AnimSlot_g val_g;
    uint32_t tag_g;
};

typedef dictionary_slot_g_AnimKey_g_AnimSlot_g *r_dictionary_slot_g_AnimKey_g_AnimSlot_g GS_ALIGN1;
typedef AnimSlot_g *r_AnimSlot_g GS_ALIGN1;
typedef AnimSlot_g *o_AnimSlot_g GS_ALIGN1;
typedef gs_u64 *r_u64 GS_ALIGN1;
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
gs_i64 v1_anims_new(void);
void v1_anims_free(gs_i64 gs_export_arg0);
void v1_anims_begin(gs_i64 gs_export_arg0_2, gs_f32 gs_export_arg1);
gs_f32 v1_anims_spring(gs_i64 gs_export_arg0_3, sl_u8 gs_export_arg1_2, gs_u32 gs_export_arg2, gs_f32 gs_export_arg3, gs_f32 gs_export_arg4);
gs_f32 v1_anims_spring_damped(gs_i64 gs_export_arg0_4, sl_u8 gs_export_arg1_3, gs_u32 gs_export_arg2_2, gs_f32 gs_export_arg3_2, gs_f32 gs_export_arg4_2, gs_f32 gs_export_arg5);
gs_f32 v1_anims_toggle(gs_i64 gs_export_arg0_5, sl_u8 gs_export_arg1_4, gs_u32 gs_export_arg2_3, uint8_t gs_export_arg3_3, gs_f32 gs_export_arg4_3);
gs_f32 v1_anims_pop(gs_i64 gs_export_arg0_6, sl_u8 gs_export_arg1_5, gs_u32 gs_export_arg2_4, uint8_t gs_export_arg3_4);
void v1_anims_snap(gs_i64 gs_export_arg0_7, sl_u8 gs_export_arg1_6, gs_u32 gs_export_arg2_5, gs_f32 gs_export_arg3_5);
V1AnimValue_g v1_anims_value(gs_i64 gs_export_arg0_8, sl_u8 gs_export_arg1_7, gs_u32 gs_export_arg2_6);
uint8_t v1_anims_moving(gs_i64 gs_export_arg0_9);
gs_f32 v1_anims_dt(gs_i64 gs_export_arg0_10);
#ifdef __cplusplus
}
#endif
