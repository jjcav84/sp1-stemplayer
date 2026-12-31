// sp1ring — the native streaming core: files -> ring -> mix -> sample out.
//
// Replaces the python chunk-refill architecture wholesale. The failure it
// answers: nRF audio generation is cooperative (port background tasks), not
// interrupt-driven — so every python-side refill, GC pass, or print longer
// than the I2S DMA slack starves the hardware directly. Depth-2 double
// banking gave the producer one 35 ms chunk of slack, and sparse collisions
// of small costs tipped individual chunks: the measured dropout signature.
//
// Here the producer is native and self-scheduled: the pump runs from the
// port background tick (same fabric as i2s_background), topping up deep
// per-stem rings in small slices. The consumer is an audiosample that mixes
// all stems in C with live integer levels. Python parses WAVs, hands over
// pre-seeked file objects, then runs a control loop with NO deadlines —
// faders, buttons, tuner at whatever cadence; jitter is irrelevant because
// the stream no longer passes through it.
//
// Synchronization truth: this port is single-threaded cooperative. The pump
// and the consumer both execute inside background-task passes, never
// concurrently; ring positions are monotonic 32-bit byte counters, masked
// into power-of-two rings — correct by construction.
//
// Stem sync is sacred: all rings advance in lockstep. A starved frame holds
// the previous mixed output rather than slipping stem alignment, and counts
// the starve so the instrument stays honest.

#include "py/runtime.h"
#include "py/obj.h"
#include "py/objproperty.h"
#include "py/stream.h"
#include <string.h>

#include "shared-module/audiocore/__init__.h"

#define SP1RP_RATE        48000
#define SP1RP_BUFFER_LEN  2048

#define SP1RP_STEMS       4
#define SP1RP_RING_SHIFT  14                      // 16 KiB per stem — 85 ms deep
#define SP1RP_RING_BYTES  (1 << SP1RP_RING_SHIFT)
#define SP1RP_RING_MASK   (SP1RP_RING_BYTES - 1)
#define SP1RP_SLICE       2048                    // producer read slice: ~1.5 ms

static uint8_t rp_rings[SP1RP_STEMS][SP1RP_RING_BYTES] __attribute__((aligned(4)));
static uint8_t rp_dma_buf[2][SP1RP_BUFFER_LEN] __attribute__((aligned(4)));

typedef struct {
    audiosample_base_t base;
    uint8_t last_buf_idx;

    mp_obj_t files[SP1RP_STEMS];
    uint32_t data_bytes[SP1RP_STEMS];   // PCM bytes per stem, from python's wav parse
    uint32_t produced[SP1RP_STEMS];     // bytes read from file so far
    bool eof[SP1RP_STEMS];
    bool active;

    // ring positions — monotonic byte counters, mask into the ring
    volatile uint32_t rpos[SP1RP_STEMS];
    volatile uint32_t wpos[SP1RP_STEMS];

    int32_t level_q[SP1RP_STEMS];       // q15 per-stem mix levels
    float level_f[SP1RP_STEMS];

    uint32_t frames_out;                // stereo frames emitted
    uint32_t total_frames;              // song length in frames (min stem)
    uint32_t underruns;
    uint32_t starve_frames;
    uint32_t ring_low[SP1RP_STEMS];     // low-water occupancy per stem, bytes
    int16_t hold_l, hold_r;             // last mixed frame — the hold on starve
    bool more_data;
} sp1rp_obj_t;

// the one live instance, for the pump hook. construction registers it.
static sp1rp_obj_t *rp_live;

void sp1core_pump_tick(void);

static inline uint32_t rp_occupancy(sp1rp_obj_t *self, int stem) {
    return self->wpos[stem] - self->rpos[stem];
}

// --- the producer pump ------------------------------------------------------
// Called from port_background_tick — same serialized fabric as i2s service.
// Cost discipline: one slice per stem per pass, ~1.5 ms worst per read,
// most passes find full rings and cost microseconds.

void sp1core_pump_tick(void) {
    // reentrancy guard: if the storage driver yields to background tasks
    // mid-read, the tick can fire again inside this very loop — a nested pass
    // would write at positions the outer pass already advanced past. the work
    // is slack-driven, so dropping nested passes costs nothing.
    static bool in_pump = false;
    if (in_pump) {
        return;
    }
    in_pump = true;
    sp1rp_obj_t *self = rp_live;
    if (self == NULL || !self->active) {
        in_pump = false;
        return;
    }
    for (int stem = 0; stem < SP1RP_STEMS; stem++) {
        if (self->eof[stem] || self->files[stem] == MP_OBJ_NULL) {
            continue;
        }
        uint32_t occ = rp_occupancy(self, stem);
        uint32_t space = occ >= SP1RP_RING_BYTES ? 0 : SP1RP_RING_BYTES - occ;
        uint32_t want = self->data_bytes[stem] - self->produced[stem];
        if (want == 0) {
            self->eof[stem] = true;
            continue;
        }
        if (space < SP1RP_SLICE && space < want) {
            continue;  // ring too full for a clean slice — next pass
        }
        uint32_t n = SP1RP_SLICE;
        if (n > want) {
            n = want;
        }
        if (n > space) {
            n = space;
        }
        // respect the ring wrap: read contiguously up to the end of the ring
        uint32_t idx = self->wpos[stem] & SP1RP_RING_MASK;
        if (idx + n > SP1RP_RING_BYTES) {
            n = SP1RP_RING_BYTES - idx;
        }
        n &= ~3u;  // frame alignment
        if (n == 0) {
            continue;
        }
        int errcode = 0;
        mp_uint_t got = mp_stream_rw(self->files[stem],
            rp_rings[stem] + idx, n, &errcode, MP_STREAM_RW_READ);
        if (errcode != 0 || got == 0) {
            self->eof[stem] = true;
            continue;
        }
        self->wpos[stem] += got;
        self->produced[stem] += got;
        if (self->produced[stem] >= self->data_bytes[stem]) {
            self->eof[stem] = true;
        }
    }
    in_pump = false;
}

// --- audiosample protocol ---------------------------------------------------

static void sp1rp_reset_buffer(mp_obj_t obj_in, bool single_channel_output, uint8_t channel) {
    memset(rp_dma_buf[0], 0, SP1RP_BUFFER_LEN);
    memset(rp_dma_buf[1], 0, SP1RP_BUFFER_LEN);
}

static audioio_get_buffer_result_t sp1rp_get_buffer(mp_obj_t obj_in,
    bool single_channel_output, uint8_t channel,
    uint8_t **buffer, uint32_t *buffer_length) {

    sp1rp_obj_t *self = MP_OBJ_TO_PTR(obj_in);
    self->last_buf_idx = !self->last_buf_idx;
    int16_t *out = (int16_t *)rp_dma_buf[self->last_buf_idx];
    const uint32_t out_frames = SP1RP_BUFFER_LEN / 4;

    int16_t hl = self->hold_l;
    int16_t hr = self->hold_r;
    bool starved_this_buffer = false;

    for (uint32_t f = 0; f < out_frames; f++) {
        if (self->frames_out >= self->total_frames) {
            // song over — emit silence; the sample chain ends when python stops us
            out[f * 2] = 0;
            out[f * 2 + 1] = 0;
            continue;
        }
        // all stems must have a frame available — lockstep or hold
        bool all = true;
        for (int stem = 0; stem < SP1RP_STEMS; stem++) {
            uint32_t occ = rp_occupancy(self, stem);
            if (occ < self->ring_low[stem]) {
                self->ring_low[stem] = occ;
            }
            if (occ < 4) {
                all = false;
            }
        }
        if (!all) {
            starved_this_buffer = true;
            self->starve_frames++;
            out[f * 2] = hl;
            out[f * 2 + 1] = hr;
            continue;
        }
        int32_t acc_l = 0;
        int32_t acc_r = 0;
        for (int stem = 0; stem < SP1RP_STEMS; stem++) {
            uint32_t idx = self->rpos[stem] & SP1RP_RING_MASK;
            int16_t *frame = (int16_t *)(rp_rings[stem] + idx);
            int32_t q = self->level_q[stem];
            acc_l += (frame[0] * q) >> 15;
            acc_r += (frame[1] * q) >> 15;
            self->rpos[stem] += 4;
        }
        if (acc_l > 32767) {
            acc_l = 32767;
        } else if (acc_l < -32768) {
            acc_l = -32768;
        }
        if (acc_r > 32767) {
            acc_r = 32767;
        } else if (acc_r < -32768) {
            acc_r = -32768;
        }
        hl = (int16_t)acc_l;
        hr = (int16_t)acc_r;
        out[f * 2] = hl;
        out[f * 2 + 1] = hr;
        self->frames_out++;
    }
    if (starved_this_buffer) {
        self->underruns++;
    }
    self->hold_l = hl;
    self->hold_r = hr;

    *buffer = rp_dma_buf[self->last_buf_idx];
    *buffer_length = SP1RP_BUFFER_LEN;
    return GET_BUFFER_MORE_DATA;
}

static const audiosample_p_t sp1rp_proto = {
    MP_PROTO_IMPLEMENT(MP_QSTR_protocol_audiosample)
    .reset_buffer = sp1rp_reset_buffer,
    .get_buffer = sp1rp_get_buffer,
};

// --- python-visible methods ---------------------------------------------------

// play(files_tuple, data_bytes_tuple) — files pre-seeked to PCM data start.
static mp_obj_t sp1rp_play(mp_obj_t self_in, mp_obj_t files_in, mp_obj_t sizes_in) {
    sp1rp_obj_t *self = MP_OBJ_TO_PTR(self_in);
    mp_obj_t *files;
    mp_obj_t *sizes;
    size_t nfiles = 0, nsizes = 0;
    mp_obj_get_array(files_in, &nfiles, &files);
    mp_obj_get_array(sizes_in, &nsizes, &sizes);
    if (nfiles != SP1RP_STEMS || nsizes != SP1RP_STEMS) {
        mp_raise_ValueError(MP_ERROR_TEXT("need 4 files and 4 sizes"));
    }
    uint32_t min_frames = 0xFFFFFFFF;
    for (int stem = 0; stem < SP1RP_STEMS; stem++) {
        mp_get_stream_raise(files[stem], MP_STREAM_OP_READ);
        self->files[stem] = files[stem];
        uint32_t db = (uint32_t)mp_obj_get_int(sizes[stem]) & ~3u;
        self->data_bytes[stem] = db;
        self->produced[stem] = 0;
        self->eof[stem] = false;
        self->rpos[stem] = 0;
        self->wpos[stem] = 0;
        self->ring_low[stem] = SP1RP_RING_BYTES;
        uint32_t fr = db / 4;
        if (fr < min_frames) {
            min_frames = fr;
        }
    }
    self->total_frames = min_frames;
    self->frames_out = 0;
    self->underruns = 0;
    self->starve_frames = 0;
    self->hold_l = 0;
    self->hold_r = 0;
    self->active = true;
    rp_live = self;
    // prefill synchronously so the first pull has audio ready
    for (int i = 0; i < 8; i++) {
        sp1core_pump_tick();
    }
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_3(sp1rp_play_obj, sp1rp_play);

static mp_obj_t sp1rp_stop(mp_obj_t self_in) {
    sp1rp_obj_t *self = MP_OBJ_TO_PTR(self_in);
    self->active = false;
    for (int stem = 0; stem < SP1RP_STEMS; stem++) {
        self->files[stem] = MP_OBJ_NULL;
    }
    if (rp_live == self) {
        rp_live = NULL;
    }
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(sp1rp_stop_obj, sp1rp_stop);

static mp_obj_t sp1rp_set_level(mp_obj_t self_in, mp_obj_t stem_in, mp_obj_t lvl_in) {
    sp1rp_obj_t *self = MP_OBJ_TO_PTR(self_in);
    mp_int_t stem = mp_obj_get_int(stem_in);
    if (stem < 0 || stem >= SP1RP_STEMS) {
        mp_raise_ValueError(MP_ERROR_TEXT("stem out of range"));
    }
    float lvl = mp_obj_get_float(lvl_in);
    if (lvl < 0.0f) {
        lvl = 0.0f;
    }
    self->level_f[stem] = lvl;
    int32_t q = (int32_t)(lvl * 32768.0f);
    if (q > 131071) {
        q = 131071;
    }
    self->level_q[stem] = q;
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_3(sp1rp_set_level_obj, sp1rp_set_level);

static mp_obj_t sp1rp_get_level(mp_obj_t self_in, mp_obj_t stem_in) {
    sp1rp_obj_t *self = MP_OBJ_TO_PTR(self_in);
    mp_int_t stem = mp_obj_get_int(stem_in);
    if (stem < 0 || stem >= SP1RP_STEMS) {
        mp_raise_ValueError(MP_ERROR_TEXT("stem out of range"));
    }
    return mp_obj_new_float(self->level_f[stem]);
}
static MP_DEFINE_CONST_FUN_OBJ_2(sp1rp_get_level_obj, sp1rp_get_level);

static mp_obj_t sp1rp_get_playing(mp_obj_t self_in) {
    sp1rp_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_bool(self->active && self->frames_out < self->total_frames);
}
static mp_obj_t sp1rp_get_position(mp_obj_t self_in) {
    sp1rp_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_int(self->frames_out);
}
static mp_obj_t sp1rp_get_total_frames(mp_obj_t self_in) {
    sp1rp_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_int(self->total_frames);
}
static mp_obj_t sp1rp_get_underruns(mp_obj_t self_in) {
    sp1rp_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_int(self->underruns);
}
static mp_obj_t sp1rp_get_starve_frames(mp_obj_t self_in) {
    sp1rp_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_int(self->starve_frames);
}
static mp_obj_t sp1rp_ring_occupancy(mp_obj_t self_in) {
    sp1rp_obj_t *self = MP_OBJ_TO_PTR(self_in);
    mp_obj_t items[SP1RP_STEMS];
    for (int stem = 0; stem < SP1RP_STEMS; stem++) {
        items[stem] = mp_obj_new_int(rp_occupancy(self, stem));
    }
    return mp_obj_new_tuple(SP1RP_STEMS, items);
}
static mp_obj_t sp1rp_debug_pos(mp_obj_t self_in) {
    sp1rp_obj_t *self = MP_OBJ_TO_PTR(self_in);
    // interleaved wpos,rpos,produced per stem — 12 numbers
    mp_obj_t items[SP1RP_STEMS * 3];
    for (int stem = 0; stem < SP1RP_STEMS; stem++) {
        items[stem * 3] = mp_obj_new_int_from_uint(self->wpos[stem]);
        items[stem * 3 + 1] = mp_obj_new_int_from_uint(self->rpos[stem]);
        items[stem * 3 + 2] = mp_obj_new_int_from_uint(self->produced[stem]);
    }
    return mp_obj_new_tuple(SP1RP_STEMS * 3, items);
}
static mp_obj_t sp1rp_ring_lows(mp_obj_t self_in) {
    sp1rp_obj_t *self = MP_OBJ_TO_PTR(self_in);
    mp_obj_t items[SP1RP_STEMS];
    for (int stem = 0; stem < SP1RP_STEMS; stem++) {
        items[stem] = mp_obj_new_int(self->ring_low[stem]);
    }
    return mp_obj_new_tuple(SP1RP_STEMS, items);
}
static mp_obj_t sp1rp_get_sample_rate(mp_obj_t self_in) {
    return MP_OBJ_NEW_SMALL_INT(SP1RP_RATE);
}
static mp_obj_t sp1rp_get_bits_per_sample(mp_obj_t self_in) {
    return MP_OBJ_NEW_SMALL_INT(16);
}
static mp_obj_t sp1rp_get_channel_count(mp_obj_t self_in) {
    return MP_OBJ_NEW_SMALL_INT(2);
}

MP_PROPERTY_GETSET_FN(sp1rp_playing_prop, sp1rp_get_playing, NULL);
MP_PROPERTY_GETSET_FN(sp1rp_position_prop, sp1rp_get_position, NULL);
MP_PROPERTY_GETSET_FN(sp1rp_total_frames_prop, sp1rp_get_total_frames, NULL);
MP_PROPERTY_GETSET_FN(sp1rp_underruns_prop, sp1rp_get_underruns, NULL);
MP_PROPERTY_GETSET_FN(sp1rp_starve_frames_prop, sp1rp_get_starve_frames, NULL);
MP_PROPERTY_GETSET_FN(sp1rp_sample_rate_prop, sp1rp_get_sample_rate, NULL);
MP_PROPERTY_GETSET_FN(sp1rp_bits_per_sample_prop, sp1rp_get_bits_per_sample, NULL);
MP_PROPERTY_GETSET_FN(sp1rp_channel_count_prop, sp1rp_get_channel_count, NULL);
MP_PROPERTY_GETSET_FN(sp1rp_debug_pos_prop, sp1rp_debug_pos, NULL);
MP_PROPERTY_GETSET_FN(sp1rp_ring_occupancy_prop, sp1rp_ring_occupancy, NULL);
MP_PROPERTY_GETSET_FN(sp1rp_ring_lows_prop, sp1rp_ring_lows, NULL);

// --- constructor --------------------------------------------------------------

static mp_obj_t sp1rp_make_new(const mp_obj_type_t *type, size_t n_args, size_t n_kw, const mp_obj_t *all_args) {
    sp1rp_obj_t *self = mp_obj_malloc(sp1rp_obj_t, type);

    self->base.bits_per_sample = 16;
    self->base.samples_signed = 1;
    self->base.channel_count = 2;
    self->base.sample_rate = SP1RP_RATE;
    self->base.single_buffer = false;
    self->base.max_buffer_length = SP1RP_BUFFER_LEN;

    self->last_buf_idx = 1;
    for (int stem = 0; stem < SP1RP_STEMS; stem++) {
        self->files[stem] = MP_OBJ_NULL;
        self->level_q[stem] = 32768;  // unity
        self->level_f[stem] = 1.0f;
        self->ring_low[stem] = SP1RP_RING_BYTES;
    }
    self->active = false;
    self->frames_out = 0;
    self->total_frames = 0;
    self->underruns = 0;
    self->starve_frames = 0;
    self->hold_l = 0;
    self->hold_r = 0;
    rp_live = self;
    return MP_OBJ_FROM_PTR(self);
}

static const mp_rom_map_elem_t sp1rp_locals_dict_table[] = {
    { MP_ROM_QSTR(MP_QSTR_play),          MP_ROM_PTR(&sp1rp_play_obj) },
    { MP_ROM_QSTR(MP_QSTR_stop),          MP_ROM_PTR(&sp1rp_stop_obj) },
    { MP_ROM_QSTR(MP_QSTR_set_level),     MP_ROM_PTR(&sp1rp_set_level_obj) },
    { MP_ROM_QSTR(MP_QSTR_get_level),     MP_ROM_PTR(&sp1rp_get_level_obj) },
    { MP_ROM_QSTR(MP_QSTR_playing),       MP_ROM_PTR(&sp1rp_playing_prop) },
    { MP_ROM_QSTR(MP_QSTR_position),      MP_ROM_PTR(&sp1rp_position_prop) },
    { MP_ROM_QSTR(MP_QSTR_total_frames),  MP_ROM_PTR(&sp1rp_total_frames_prop) },
    { MP_ROM_QSTR(MP_QSTR_underruns),     MP_ROM_PTR(&sp1rp_underruns_prop) },
    { MP_ROM_QSTR(MP_QSTR_starve_frames), MP_ROM_PTR(&sp1rp_starve_frames_prop) },
    { MP_ROM_QSTR(MP_QSTR_debug_pos), MP_ROM_PTR(&sp1rp_debug_pos_prop) },
    { MP_ROM_QSTR(MP_QSTR_ring_occupancy), MP_ROM_PTR(&sp1rp_ring_occupancy_prop) },
    { MP_ROM_QSTR(MP_QSTR_ring_lows),     MP_ROM_PTR(&sp1rp_ring_lows_prop) },
    { MP_ROM_QSTR(MP_QSTR_sample_rate),   MP_ROM_PTR(&sp1rp_sample_rate_prop) },
    { MP_ROM_QSTR(MP_QSTR_bits_per_sample), MP_ROM_PTR(&sp1rp_bits_per_sample_prop) },
    { MP_ROM_QSTR(MP_QSTR_channel_count), MP_ROM_PTR(&sp1rp_channel_count_prop) },
};
static MP_DEFINE_CONST_DICT(sp1rp_locals_dict, sp1rp_locals_dict_table);

MP_DEFINE_CONST_OBJ_TYPE(
    sp1rp_type,
    MP_QSTR_RingPlayer,
    MP_TYPE_FLAG_HAS_SPECIAL_ACCESSORS,
    make_new, sp1rp_make_new,
    locals_dict, &sp1rp_locals_dict,
    protocol, &sp1rp_proto
    );
