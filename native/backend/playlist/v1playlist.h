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

typedef struct Playlist_g Playlist_g;
typedef uint8_t *r_b GS_ALIGN1;
typedef gs_u64 *r_u64 GS_ALIGN1;
typedef struct Direction_g Direction_g;
typedef Direction_g *r_Direction_g GS_ALIGN1;
struct Playlist_g {
    gs_rref queue_g;
    gs_rref history_g;
    r_b has_current_g;
    r_u64 current_id_g;
    r_b has_loading_g;
    r_u64 load_id_g;
    r_Direction_g load_dir_g;
};

enum {
    Direction_g_Forward_g_k = 0,
    Direction_g_Back_g_k = 1,
};

struct Direction_g {
    uint8_t tag;
};

typedef Playlist_g *r_Playlist_g GS_ALIGN1;
typedef struct V1PlResult_g V1PlResult_g;
struct V1PlResult_g {
    uint64_t ok_g;
    uint64_t id_g;
};

typedef struct { gs_u64 *data; int64_t len; } sl_u64;

typedef struct { uint8_t *data; int64_t len; } sl_u8;

#pragma pack(pop)

#ifdef __cplusplus
extern "C" {
#endif
void goose_init(int argc, char **argv);
void goose_exit(void);
gs_i64 v1pl_new(void);
void v1pl_free(gs_i64 gs_export_arg0);
V1PlResult_g v1pl_play_from(gs_i64 gs_export_arg0_2, sl_u64 gs_export_arg1, gs_i64 gs_export_arg2);
V1PlResult_g v1pl_play_one(gs_i64 gs_export_arg0_3, gs_u64 gs_export_arg1_2);
V1PlResult_g v1pl_next(gs_i64 gs_export_arg0_4);
V1PlResult_g v1pl_back(gs_i64 gs_export_arg0_5, uint8_t gs_export_arg1_3);
V1PlResult_g v1pl_skip_to(gs_i64 gs_export_arg0_6, gs_i64 gs_export_arg1_4);
V1PlResult_g v1pl_finished(gs_i64 gs_export_arg0_7);
V1PlResult_g v1pl_started(gs_i64 gs_export_arg0_8, gs_u64 gs_export_arg1_5);
gs_i64 v1pl_load_failed(gs_i64 gs_export_arg0_9, gs_u64 gs_export_arg1_6);
void v1pl_enqueue(gs_i64 gs_export_arg0_10, gs_u64 gs_export_arg1_7);
V1PlResult_g v1pl_remove_queued(gs_i64 gs_export_arg0_11, gs_i64 gs_export_arg1_8);
void v1pl_move_queued(gs_i64 gs_export_arg0_12, gs_i64 gs_export_arg1_9, gs_i64 gs_export_arg2_2);
void v1pl_stopped(gs_i64 gs_export_arg0_13);
gs_i64 v1pl_is_loading(gs_i64 gs_export_arg0_14);
V1PlResult_g v1pl_loading_id(gs_i64 gs_export_arg0_15);
V1PlResult_g v1pl_current(gs_i64 gs_export_arg0_16);
gs_i64 v1pl_queue_len(gs_i64 gs_export_arg0_17);
V1PlResult_g v1pl_queue_at(gs_i64 gs_export_arg0_18, gs_i64 gs_export_arg1_10);
gs_i64 v1pl_history_len(gs_i64 gs_export_arg0_19);
V1PlResult_g v1pl_history_at(gs_i64 gs_export_arg0_20, gs_i64 gs_export_arg1_11);
#ifdef __cplusplus
}
#endif
