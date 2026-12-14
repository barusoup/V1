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

typedef struct ArtistVault_g ArtistVault_g;
typedef uint8_t *r_b GS_ALIGN1;
typedef gs_u64 *r_u64 GS_ALIGN1;
struct ArtistVault_g {
    r_b has_disk_g;
    gs_rref entries_g;
    gs_rref warm_g;
    gs_rref disk_pages_g;
    r_u64 clock_g;
    gs_rref order_g;
    r_b order_dirty_g;
};

typedef struct Library_g Library_g;
typedef gs_i64 *r_i64 GS_ALIGN1;
struct Library_g {
    r_b has_disk_g;
    r_u64 now_secs_g;
    gs_rref songs_g;
    gs_rref albums_g;
    gs_rref limbo_g;
    r_i64 vault_slot_g;
    gs_rref inflight_g;
    r_b downloading_g;
    gs_rref retry_g;
    r_u64 version_g;
    gs_rref song_order_g;
    r_u64 song_order_ver_g;
    r_i64 song_order_ghosts_g;
    r_b song_order_ok_g;
    gs_rref album_order_g;
    r_u64 album_order_ver_g;
    r_b album_order_ok_g;
    gs_rref files_g;
    gs_rref removed_files_g;
};

typedef Library_g *r_Library_g GS_ALIGN1;
typedef struct { uint16_t len; uint8_t e[256]; } l256_u8;

typedef l256_u8 *r_l256_u8 GS_ALIGN1;
typedef struct { gs_u64 *data; int64_t len; } sl_u64;

typedef struct SongHitRec_g SongHitRec_g;
typedef struct { uint8_t len; uint64_t e[8]; } l8_u64;

struct SongHitRec_g {
    uint64_t video_id_g;
    l256_u8 title_g;
    int64_t title_len_g;
    l256_u8 artists_g;
    int64_t artists_len_g;
    int64_t artists_count_g;
    uint8_t has_album_g;
    l256_u8 album_g;
    int64_t album_len_g;
    uint8_t has_duration_g;
    l256_u8 duration_g;
    int64_t duration_len_g;
    uint8_t has_thumbnail_g;
    l256_u8 thumbnail_g;
    int64_t thumb_len_g;
    uint8_t has_artist_id_g;
    uint64_t artist_id_g;
    uint8_t has_album_id_g;
    uint64_t album_id_g;
    l8_u64 artist_ids_g;
    int64_t artist_ids_count_g;
};

typedef struct Effects_g Effects_g;
typedef struct CoverRec_g CoverRec_g;
struct CoverRec_g {
    l256_u8 text_g;
    int64_t text_len_g;
};

typedef struct { uint8_t len; CoverRec_g e[64]; } l64_CoverRec_g;

struct Effects_g {
    l64_CoverRec_g covers_g;
    int64_t covers_count_g;
    gs_rhdr downloads_g;
};

typedef struct SongRec_g SongRec_g;
typedef struct { uint8_t len; uint64_t e[16]; } l16_u64;

struct SongRec_g {
    SongHitRec_g hit_g;
    uint64_t saved_at_g;
    uint8_t direct_g;
    l16_u64 albums_g;
    int64_t albums_count_g;
    uint8_t downloaded_g;
    uint8_t has_loudness_g;
    double loudness_db_g;
    uint8_t has_duration_s_g;
    double duration_secs_g;
};

typedef struct Job_g Job_g;
struct Job_g {
    uint64_t video_id_g;
    l256_u8 title_g;
    int64_t title_len_g;
    l256_u8 artist_g;
    int64_t artist_len_g;
    uint8_t has_album_g;
    l256_u8 album_g;
    int64_t album_len_g;
};

typedef struct AlbumPageRec_g AlbumPageRec_g;
typedef struct { uint8_t len; SongHitRec_g e[64]; } l64_SongHitRec_g;

struct AlbumPageRec_g {
    uint64_t browse_id_g;
    l256_u8 title_g;
    int64_t title_len_g;
    l256_u8 artist_g;
    int64_t artist_len_g;
    uint8_t has_artist_id_g;
    uint64_t artist_id_g;
    l256_u8 meta_g;
    int64_t meta_len_g;
    uint8_t has_thumbnail_g;
    l256_u8 thumbnail_g;
    int64_t thumb_len_g;
    l64_SongHitRec_g tracks_g;
    int64_t tracks_count_g;
};

typedef struct ArtistPageRec_g ArtistPageRec_g;
struct ArtistPageRec_g {
    uint64_t id_g;
    l256_u8 name_g;
    int64_t name_len_g;
    uint8_t has_thumb_g;
    l256_u8 thumbnail_g;
    int64_t thumb_len_g;
    l256_u8 songs_title_g;
    int64_t songs_title_len_g;
};

typedef SongHitRec_g *r_SongHitRec_g GS_ALIGN1;
typedef struct json_Node_g4 json_Node_g4;
typedef json_Node_g4 *o_json_Node_g4 GS_ALIGN1;
typedef struct json_Number_g4 json_Number_g4;
struct json_Number_g4 {
    double value_g;
    int64_t int_g;
    uint8_t is_int_g;
    int64_t end_g;
};

typedef json_Node_g4 *r_json_Node_g4 GS_ALIGN1;
typedef ArtistVault_g *r_ArtistVault_g GS_ALIGN1;
typedef struct LimboRec_g LimboRec_g;
struct LimboRec_g {
    SongRec_g rec_g;
    int64_t until_g;
};

typedef struct AlbumRec_g AlbumRec_g;
struct AlbumRec_g {
    AlbumPageRec_g page_g;
    uint64_t saved_at_g;
};

typedef struct ArtistEntry_g ArtistEntry_g;
struct ArtistEntry_g {
    uint64_t id_g;
    l256_u8 name_g;
    int64_t name_len_g;
    uint8_t has_thumb_g;
    l256_u8 thumbnail_g;
    int64_t thumb_len_g;
    uint64_t saved_at_g;
    uint64_t fetched_at_g;
};

typedef struct Warm_g Warm_g;
struct Warm_g {
    ArtistPageRec_g page_g;
    uint64_t used_g;
};

typedef struct RetryRec_g RetryRec_g;
struct RetryRec_g {
    uint64_t id_g;
    int64_t tries_g;
    int64_t at_g;
};

typedef struct { SongHitRec_g *data; int64_t len; } sl_SongHitRec_g;

typedef struct { uint8_t e[21]; } a21_u8;

typedef a21_u8 *r_a21_u8 GS_ALIGN1;
typedef struct { double e[1]; } a1_f64;

typedef struct json_Value_g4 json_Value_g4;
enum {
    json_Value_g4_Null_g_k = 0,
    json_Value_g4_Bool_g_k = 1,
    json_Value_g4_Int_g_k = 2,
    json_Value_g4_Num_g_k = 3,
    json_Value_g4_Str_g_k = 4,
    json_Value_g4_Arr_g_k = 5,
    json_Value_g4_Obj_g_k = 6,
};

typedef struct json_Value_g4_Bool_p json_Value_g4_Bool_p;
struct json_Value_g4_Bool_p {
    uint8_t v_g;
};

typedef struct json_Value_g4_Int_p json_Value_g4_Int_p;
struct json_Value_g4_Int_p {
    int64_t v_g;
};

typedef struct json_Value_g4_Num_p json_Value_g4_Num_p;
struct json_Value_g4_Num_p {
    double v_g;
};

typedef struct json_Value_g4_Str_p json_Value_g4_Str_p;
struct json_Value_g4_Str_p {
    sl_u8 s_g;
};

typedef struct json_Value_g4_Arr_p json_Value_g4_Arr_p;
struct json_Value_g4_Arr_p {
    int64_t count_g;
};

typedef struct json_Value_g4_Obj_p json_Value_g4_Obj_p;
struct json_Value_g4_Obj_p {
    int64_t count_g;
};

struct json_Value_g4 {
    uint8_t tag;
    union {
        json_Value_g4_Bool_p v_Bool_g;
        json_Value_g4_Int_p v_Int_g;
        json_Value_g4_Num_p v_Num_g;
        json_Value_g4_Str_p v_Str_g;
        json_Value_g4_Arr_p v_Arr_g;
        json_Value_g4_Obj_p v_Obj_g;
    } u;
};

struct json_Node_g4 {
    uint32_t next_g;
    uint32_t first_g;
    sl_u8 key_g;
    json_Value_g4 val_g;
};

typedef struct json_Open_g4 json_Open_g4;
struct json_Open_g4 {
    json_Node_g4 * node_g;
    json_Node_g4 * last_g;
    int64_t count_g;
    uint8_t is_obj_g;
};

typedef gs_u32 *r_u32 GS_ALIGN1;
typedef gs_i32 *r_i32 GS_ALIGN1;
typedef struct { gs_u32 *data; int64_t len; } sl_u32;

typedef struct { uint8_t e[1]; } a1_u8;

typedef struct { ArtistEntry_g *data; int64_t len; } sl_ArtistEntry_g;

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

#pragma pack(pop)

#ifdef __cplusplus
extern "C" {
#endif
void goose_init(int argc, char **argv);
void goose_exit(void);
gs_i64 v1lib_new(gs_i64 gs_export_arg0);
void v1lib_free(gs_i64 gs_export_arg0_2);
void v1lib_set_now(gs_i64 gs_export_arg0_3, gs_i64 gs_export_arg1);
gs_i64 v1lib_intern(gs_i64 gs_export_arg0_4, sl_u8 gs_export_arg1_2);
gs_i64 v1lib_id_text(gs_i64 gs_export_arg0_5, gs_u64 gs_export_arg1_3, sl_u8 gs_export_arg2, gs_i64 gs_export_arg3);
gs_i64 v1lib_version(gs_i64 gs_export_arg0_6);
gs_i64 v1lib_put_hit(gs_i64 gs_export_arg0_7, gs_u64 gs_export_arg1_4, sl_u8 gs_export_arg2_2, sl_u8 gs_export_arg3_2, sl_u8 gs_export_arg4, sl_u8 gs_export_arg5, sl_u8 gs_export_arg6, gs_i64 gs_export_arg7, gs_i64 gs_export_arg8, gs_i64 gs_export_arg9, gs_i64 gs_export_arg10, gs_u64 gs_export_arg11, gs_i64 gs_export_arg12, gs_u64 gs_export_arg13, sl_u64 gs_export_arg14);
gs_i64 v1lib_save_song(gs_i64 gs_export_arg0_8, gs_u64 gs_export_arg1_5, gs_i64 gs_export_arg2_3);
void v1lib_unsave_song(gs_i64 gs_export_arg0_9, gs_u64 gs_export_arg1_6, gs_i64 gs_export_arg2_4);
gs_i64 v1lib_put_album(gs_i64 gs_export_arg0_10, gs_u64 gs_export_arg1_7, sl_u8 gs_export_arg2_5, sl_u8 gs_export_arg3_3, sl_u8 gs_export_arg4_2, sl_u8 gs_export_arg5_2, gs_i64 gs_export_arg6_2, gs_i64 gs_export_arg7_2, gs_u64 gs_export_arg8_2);
gs_i64 v1lib_album_add_track(gs_i64 gs_export_arg0_11, gs_u64 gs_export_arg1_8, sl_u8 gs_export_arg2_6, sl_u8 gs_export_arg3_4, sl_u8 gs_export_arg4_3, sl_u8 gs_export_arg5_3, sl_u8 gs_export_arg6_3, gs_i64 gs_export_arg7_3, gs_i64 gs_export_arg8_3, gs_i64 gs_export_arg9_2, gs_i64 gs_export_arg10_2, gs_u64 gs_export_arg11_2, gs_i64 gs_export_arg12_2, gs_u64 gs_export_arg13_2, sl_u64 gs_export_arg14_2);
gs_i64 v1lib_save_album(gs_i64 gs_export_arg0_12, gs_u64 gs_export_arg1_9, gs_i64 gs_export_arg2_7);
void v1lib_unsave_album(gs_i64 gs_export_arg0_13, gs_u64 gs_export_arg1_10, gs_i64 gs_export_arg2_8);
gs_i64 v1lib_save_artist(gs_i64 gs_export_arg0_14, gs_u64 gs_export_arg1_11, sl_u8 gs_export_arg2_9, gs_i64 gs_export_arg3_5, sl_u8 gs_export_arg4_4);
void v1lib_unsave_artist(gs_i64 gs_export_arg0_15, gs_u64 gs_export_arg1_12);
void v1lib_refresh_artist(gs_i64 gs_export_arg0_16, gs_u64 gs_export_arg1_13, sl_u8 gs_export_arg2_10, gs_i64 gs_export_arg3_6, sl_u8 gs_export_arg4_5);
gs_i64 v1lib_downloaded(gs_i64 gs_export_arg0_17, gs_u64 gs_export_arg1_14, gs_i64 gs_export_arg2_11, gs_f64 gs_export_arg3_7, gs_i64 gs_export_arg4_6, gs_f64 gs_export_arg5_4);
void v1lib_download_failed(gs_i64 gs_export_arg0_18, gs_u64 gs_export_arg1_15, gs_i64 gs_export_arg2_12);
gs_i64 v1lib_tick(gs_i64 gs_export_arg0_19, gs_i64 gs_export_arg1_16, sl_u64 gs_export_arg2_13, gs_i64 gs_export_arg3_8);
gs_i64 v1lib_next_wake(gs_i64 gs_export_arg0_20);
void v1lib_set_downloading(gs_i64 gs_export_arg0_21, gs_i64 gs_export_arg1_17);
void v1lib_clear_downloads(gs_i64 gs_export_arg0_22);
gs_i64 v1lib_resume(gs_i64 gs_export_arg0_23, sl_u64 gs_export_arg1_18, gs_i64 gs_export_arg2_14);
void v1lib_settle(gs_i64 gs_export_arg0_24);
gs_i64 v1lib_job_count(gs_i64 gs_export_arg0_25);
gs_i64 v1lib_job_at(gs_i64 gs_export_arg0_26, gs_i64 gs_export_arg1_19, r_u64 gs_export_arg2_15, r_i64 gs_export_arg3_9, sl_u8 gs_export_arg4_7, gs_i64 gs_export_arg5_5, sl_u8 gs_export_arg6_4, gs_i64 gs_export_arg7_4, sl_u8 gs_export_arg8_4, gs_i64 gs_export_arg9_3, r_i64 gs_export_arg10_3, r_i64 gs_export_arg11_3, r_i64 gs_export_arg12_3);
gs_i64 v1lib_cover_count(gs_i64 gs_export_arg0_27);
gs_i64 v1lib_cover_at(gs_i64 gs_export_arg0_28, gs_i64 gs_export_arg1_20, sl_u8 gs_export_arg2_16, gs_i64 gs_export_arg3_10);
gs_i64 v1lib_song_saved(gs_i64 gs_export_arg0_29, gs_u64 gs_export_arg1_21);
gs_i64 v1lib_song_exists(gs_i64 gs_export_arg0_30, gs_u64 gs_export_arg1_22);
gs_i64 v1lib_local_ok(gs_i64 gs_export_arg0_31, gs_u64 gs_export_arg1_23);
gs_i64 v1lib_song_count(gs_i64 gs_export_arg0_32);
gs_i64 v1lib_album_count(gs_i64 gs_export_arg0_33);
gs_i64 v1lib_ids_songs(gs_i64 gs_export_arg0_34, sl_u64 gs_export_arg1_24, gs_i64 gs_export_arg2_17);
gs_i64 v1lib_ids_albums(gs_i64 gs_export_arg0_35, sl_u64 gs_export_arg1_25, gs_i64 gs_export_arg2_18);
gs_i64 v1lib_ids_artists(gs_i64 gs_export_arg0_36, sl_u64 gs_export_arg1_26, gs_i64 gs_export_arg2_19);
gs_i64 v1lib_song_list_count(gs_i64 gs_export_arg0_37, sl_u64 gs_export_arg1_27);
gs_i64 v1lib_song_list_at(gs_i64 gs_export_arg0_38, sl_u64 gs_export_arg1_28, gs_i64 gs_export_arg2_20, r_u64 gs_export_arg3_11);
gs_i64 v1lib_album_order_count(gs_i64 gs_export_arg0_39);
gs_i64 v1lib_album_order_at(gs_i64 gs_export_arg0_40, gs_i64 gs_export_arg1_29, r_u64 gs_export_arg2_21);
gs_i64 v1lib_fill_in(gs_i64 gs_export_arg0_41);
void v1lib_set_length(gs_i64 gs_export_arg0_42, gs_u64 gs_export_arg1_30, sl_u8 gs_export_arg2_22);
gs_i64 v1lib_index_json(gs_i64 gs_export_arg0_43, sl_u8 gs_export_arg1_31, gs_i64 gs_export_arg2_23);
gs_i64 v1lib_open_index(gs_i64 gs_export_arg0_44, sl_u8 gs_export_arg1_32);
gs_i64 v1v_new(gs_i64 gs_export_arg0_45);
void v1v_free(gs_i64 gs_export_arg0_46);
gs_i64 v1v_save(gs_i64 gs_export_arg0_47, gs_u64 gs_export_arg1_33, sl_u8 gs_export_arg2_24, gs_i64 gs_export_arg3_12, sl_u8 gs_export_arg4_8, gs_i64 gs_export_arg5_6);
void v1v_refresh(gs_i64 gs_export_arg0_48, gs_u64 gs_export_arg1_34, sl_u8 gs_export_arg2_25, gs_i64 gs_export_arg3_13, sl_u8 gs_export_arg4_9, gs_i64 gs_export_arg5_7);
void v1v_remove(gs_i64 gs_export_arg0_49, gs_u64 gs_export_arg1_35);
gs_i64 v1v_contains(gs_i64 gs_export_arg0_50, gs_u64 gs_export_arg1_36);
gs_i64 v1v_len(gs_i64 gs_export_arg0_51);
gs_i64 v1v_list_count(gs_i64 gs_export_arg0_52);
gs_i64 v1v_list_at(gs_i64 gs_export_arg0_53, gs_i64 gs_export_arg1_37, r_u64 gs_export_arg2_26);
gs_i64 v1v_stale_count(gs_i64 gs_export_arg0_54, gs_i64 gs_export_arg1_38, gs_i64 gs_export_arg2_27);
gs_i64 v1v_stale_at(gs_i64 gs_export_arg0_55, gs_i64 gs_export_arg1_39, gs_i64 gs_export_arg2_28, gs_i64 gs_export_arg3_14, r_u64 gs_export_arg4_10);
gs_i64 v1v_stale(gs_i64 gs_export_arg0_56, gs_i64 gs_export_arg1_40, gs_i64 gs_export_arg2_29, sl_u64 gs_export_arg3_15, gs_i64 gs_export_arg4_11);
gs_i64 v1v_get(gs_i64 gs_export_arg0_57, gs_u64 gs_export_arg1_41, sl_u8 gs_export_arg2_30, gs_i64 gs_export_arg3_16, sl_u8 gs_export_arg4_12, gs_i64 gs_export_arg5_8, r_i64 gs_export_arg6_5, r_i64 gs_export_arg7_5, r_i64 gs_export_arg8_5);
gs_i64 v1v_index_json(gs_i64 gs_export_arg0_58, sl_u8 gs_export_arg1_42, gs_i64 gs_export_arg2_31);
gs_i64 v1v_open_index(gs_i64 gs_export_arg0_59, sl_u8 gs_export_arg1_43);
gs_i64 v1v_page_json(gs_i64 gs_export_arg0_60, gs_u64 gs_export_arg1_44, sl_u8 gs_export_arg2_32, gs_i64 gs_export_arg3_17);
#ifdef __cplusplus
}
#endif
