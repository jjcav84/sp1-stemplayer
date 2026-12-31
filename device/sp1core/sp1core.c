// sp1core — native audio core for the SP-1 stem player.
//
// Echo with statically-allocated delay memory. The stock audiodelays.Echo
// allocates its delay line from the MicroPython GC heap, where it fragments
// against the player's eight streaming chunk banks — measured on-device as
// the wall that caps echo size and streaming chunk size together. This module
// commits its memory in .bss at link time: fragmentation-proof forever, and
// sized beyond anything the heap could ever fit.
//
// Chain-compatible with the audiosample protocol: play() a mixer into it and
// play the echo object downstream, exactly like audiodelays.Echo.
//
// Fixed format: stereo, 48kHz, 16-bit signed — what the SP-1 player uses.

#include "py/runtime.h"
#include "py/obj.h"
#include "py/objproperty.h"
#include <string.h>
#include <math.h>

#include "shared-module/audiocore/__init__.h"

#define SP1CORE_SAMPLE_RATE   48000
#define SP1CORE_BUFFER_LEN    2048   // bytes per DMA staging buffer

// The arena is committed at link time in .bss — and every byte of it comes
// straight out of the GC heap, since the heap auto-sizes to fill remaining
// RAM. The honest budget, measured on-device in the stock player: 43KB free
// during playback with a 26KB heap echo. Moving the echo static frees that
// 26KB of usage, so a 40KB arena nets free' = 43 + 26 - 40 = 29KB — positive,
// while growing the echo 134 -> 208ms. Bigger arenas wait on the real lever:
// freezing the python player into flash, which is a separate build step.
#define SP1CORE_ECHO_ARENA    (40 * 1024)
#define ECHO_MAX_FRAMES       (SP1CORE_ECHO_ARENA / 4)

static uint8_t echo_arena[SP1CORE_ECHO_ARENA] __attribute__((aligned(4)));
static uint8_t dma_buf[2][SP1CORE_BUFFER_LEN] __attribute__((aligned(4)));

// The streaming PCM arena: 2 banks x 4 stems x 6656 bytes, matching the
// player's measured-good baseline (fill ratio 0.700 in the no-FX config).
// Committed statically so the eight contiguous chunk allocations can never
// fragment the GC heap — measured on-device as the streaming wall.
// Exposed to python as bytearray-by-reference slices: the player's refill
// loop writes eMMC data straight into static memory.
#define SP1CORE_CHUNK_BYTES   6656
#define SP1CORE_BANKS         2
#define SP1CORE_STEMS         4
#define SP1CORE_PCM_ARENA     (SP1CORE_CHUNK_BYTES * SP1CORE_BANKS * SP1CORE_STEMS)

static uint8_t pcm_arena[SP1CORE_PCM_ARENA] __attribute__((aligned(4)));

// sp1core.pcm_buffer(bank, stem) -> bytearray referencing static memory.
// The player builds its memoryviews over these instead of heap allocations.
static mp_obj_t sp1core_pcm_buffer(mp_obj_t bank_in, mp_obj_t stem_in) {
    mp_int_t bank = mp_obj_get_int(bank_in);
    mp_int_t stem = mp_obj_get_int(stem_in);
    if (bank < 0 || bank >= SP1CORE_BANKS || stem < 0 || stem >= SP1CORE_STEMS) {
        mp_raise_ValueError(MP_ERROR_TEXT("bank/stem out of range"));
    }
    size_t off = ((size_t)bank * SP1CORE_STEMS + stem) * SP1CORE_CHUNK_BYTES;
    return mp_obj_new_bytearray_by_ref(SP1CORE_CHUNK_BYTES, pcm_arena + off);
}
static MP_DEFINE_CONST_FUN_OBJ_2(sp1core_pcm_buffer_obj, sp1core_pcm_buffer);

typedef struct {
    audiosample_base_t base;

    uint8_t last_buf_idx;

    // the source currently feeding us
    mp_obj_t sample;
    uint8_t *sample_remaining;
    uint32_t sample_remaining_len;   // in samples, not bytes
    bool loop;
    bool more_data;

    // echo state — positions in frames (4 bytes/frame stereo)
    uint32_t echo_len_frames;
    uint32_t write_pos;
    float delay_ms;
    float decay;
    float mix;
} sp1core_echo_obj_t;

static void echo_recalc(sp1core_echo_obj_t *self) {
    float frames = self->delay_ms * 0.001f * SP1CORE_SAMPLE_RATE;
    if (frames < 64.0f) frames = 64.0f;
    if (frames > ECHO_MAX_FRAMES) frames = ECHO_MAX_FRAMES;
    uint32_t newlen = (uint32_t)frames;
    if (newlen < self->echo_len_frames) {
        // zero the released tail so stale audio doesn't re-enter
        memset(echo_arena + newlen * 4, 0, (self->echo_len_frames - newlen) * 4);
    }
    self->echo_len_frames = newlen;
    if (self->write_pos >= newlen) {
        self->write_pos = 0;
    }
}

// --- protocol functions (C level, called by the audio output) ---------------

static void sp1core_echo_reset_buffer(mp_obj_t obj_in, bool single_channel_output, uint8_t channel) {
    memset(dma_buf[0], 0, SP1CORE_BUFFER_LEN);
    memset(dma_buf[1], 0, SP1CORE_BUFFER_LEN);
}

static audioio_get_buffer_result_t sp1core_echo_get_buffer(mp_obj_t obj_in,
    bool single_channel_output, uint8_t channel,
    uint8_t **buffer, uint32_t *buffer_length) {

    sp1core_echo_obj_t *self = MP_OBJ_TO_PTR(obj_in);
    self->last_buf_idx = !self->last_buf_idx;
    int16_t *out = (int16_t *)dma_buf[self->last_buf_idx];
    const uint32_t out_frames = SP1CORE_BUFFER_LEN / 4;

    // pull dry audio from the source into a stack staging buffer
    int16_t dry[SP1CORE_BUFFER_LEN / 2];
    uint32_t frames_done = 0;

    while (frames_done < out_frames) {
        if (self->sample_remaining_len < 2) {
            if (self->sample == MP_OBJ_NULL) {
                memset(&dry[frames_done * 2], 0, (out_frames - frames_done) * 4);
                frames_done = out_frames;
                break;
            }
            if (!self->more_data) {
                if (self->loop) {
                    audiosample_reset_buffer(self->sample, false, 0);
                } else {
                    memset(&dry[frames_done * 2], 0, (out_frames - frames_done) * 4);
                    frames_done = out_frames;
                    break;
                }
            }
            audioio_get_buffer_result_t r = audiosample_get_buffer(self->sample, false, 0,
                &self->sample_remaining, &self->sample_remaining_len);
            self->sample_remaining_len /= 2;   // bytes -> samples
            self->more_data = (r == GET_BUFFER_MORE_DATA);
            if (self->sample_remaining_len < 2 && !self->more_data) {
                memset(&dry[frames_done * 2], 0, (out_frames - frames_done) * 4);
                frames_done = out_frames;
                break;
            }
        }

        uint32_t avail_frames = self->sample_remaining_len / 2;
        uint32_t want = out_frames - frames_done;
        uint32_t n = avail_frames < want ? avail_frames : want;
        if (n == 0) {
            memset(&dry[frames_done * 2], 0, (out_frames - frames_done) * 4);
            frames_done = out_frames;
            break;
        }
        memcpy(&dry[frames_done * 2], self->sample_remaining, n * 4);
        self->sample_remaining += n * 4;
        self->sample_remaining_len -= n * 2;
        frames_done += n;
    }

    // echo DSP: circular stereo delay line in the static arena
    int16_t *line = (int16_t *)echo_arena;
    uint32_t len = self->echo_len_frames;
    if (len < 2) {
        len = 2;
    }
    float wet = self->mix;
    float dry_mix = 1.0f - wet;
    float fb = self->decay;
    uint32_t wp = self->write_pos;

    for (uint32_t f = 0; f < out_frames; f++) {
        uint32_t rp = (wp + 1) % len;
        int16_t el = line[rp * 2];
        int16_t er = line[rp * 2 + 1];
        int16_t dl = dry[f * 2];
        int16_t dr = dry[f * 2 + 1];

        float wl = dl + el * fb;
        float wr = dr + er * fb;
        if (wl > 32767.0f) {
            wl = 32767.0f;
        } else if (wl < -32768.0f) {
            wl = -32768.0f;
        }
        if (wr > 32767.0f) {
            wr = 32767.0f;
        } else if (wr < -32768.0f) {
            wr = -32768.0f;
        }
        line[wp * 2] = (int16_t)wl;
        line[wp * 2 + 1] = (int16_t)wr;

        float ol = dl * dry_mix + el * wet;
        float orr = dr * dry_mix + er * wet;
        if (ol > 32767.0f) {
            ol = 32767.0f;
        } else if (ol < -32768.0f) {
            ol = -32768.0f;
        }
        if (orr > 32767.0f) {
            orr = 32767.0f;
        } else if (orr < -32768.0f) {
            orr = -32768.0f;
        }
        out[f * 2] = (int16_t)ol;
        out[f * 2 + 1] = (int16_t)orr;

        wp = (wp + 1) % len;
    }
    self->write_pos = wp;

    *buffer = dma_buf[self->last_buf_idx];
    *buffer_length = SP1CORE_BUFFER_LEN;
    return GET_BUFFER_MORE_DATA;
}

static const audiosample_p_t sp1core_echo_proto = {
    MP_PROTO_IMPLEMENT(MP_QSTR_protocol_audiosample)
    .reset_buffer = sp1core_echo_reset_buffer,
    .get_buffer = sp1core_echo_get_buffer,
};

// --- python-visible methods -------------------------------------------------

static mp_obj_t sp1core_echo_play(mp_obj_t self_in, mp_obj_t sample) {
    sp1core_echo_obj_t *self = MP_OBJ_TO_PTR(self_in);
    audiosample_must_match(&self->base, sample, false);
    self->sample = sample;
    self->loop = true;
    audiosample_reset_buffer(sample, false, 0);
    audioio_get_buffer_result_t r = audiosample_get_buffer(sample, false, 0,
        &self->sample_remaining, &self->sample_remaining_len);
    self->sample_remaining_len /= 2;
    self->more_data = (r == GET_BUFFER_MORE_DATA);
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_2(sp1core_echo_play_obj, sp1core_echo_play);

static mp_obj_t sp1core_echo_stop(mp_obj_t self_in) {
    sp1core_echo_obj_t *self = MP_OBJ_TO_PTR(self_in);
    self->sample = MP_OBJ_NULL;
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(sp1core_echo_stop_obj, sp1core_echo_stop);

static mp_obj_t sp1core_echo_get_playing(mp_obj_t self_in) {
    sp1core_echo_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_bool(self->sample != MP_OBJ_NULL);
}

// identity properties — fixed format
static mp_obj_t sp1core_echo_get_sample_rate(mp_obj_t self_in) {
    return MP_OBJ_NEW_SMALL_INT(SP1CORE_SAMPLE_RATE);
}

static mp_obj_t sp1core_echo_get_bits_per_sample(mp_obj_t self_in) {
    return MP_OBJ_NEW_SMALL_INT(16);
}

static mp_obj_t sp1core_echo_get_channel_count(mp_obj_t self_in) {
    return MP_OBJ_NEW_SMALL_INT(2);
}

// live-tunable properties
static mp_obj_t sp1core_echo_get_delay_ms(mp_obj_t self_in) {
    sp1core_echo_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_float(self->delay_ms);
}

static mp_obj_t sp1core_echo_set_delay_ms(mp_obj_t self_in, mp_obj_t v) {
    sp1core_echo_obj_t *self = MP_OBJ_TO_PTR(self_in);
    self->delay_ms = mp_obj_get_float(v);
    echo_recalc(self);
    return mp_const_none;
}

static mp_obj_t sp1core_echo_get_decay(mp_obj_t self_in) {
    sp1core_echo_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_float(self->decay);
}

static mp_obj_t sp1core_echo_set_decay(mp_obj_t self_in, mp_obj_t v) {
    sp1core_echo_obj_t *self = MP_OBJ_TO_PTR(self_in);
    self->decay = mp_obj_get_float(v);
    return mp_const_none;
}

static mp_obj_t sp1core_echo_get_mix(mp_obj_t self_in) {
    sp1core_echo_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_float(self->mix);
}

static mp_obj_t sp1core_echo_set_mix(mp_obj_t self_in, mp_obj_t v) {
    sp1core_echo_obj_t *self = MP_OBJ_TO_PTR(self_in);
    float m = mp_obj_get_float(v);
    if (m < 0.0f) {
        m = 0.0f;
    } else if (m > 1.0f) {
        m = 1.0f;
    }
    self->mix = m;
    return mp_const_none;
}


MP_PROPERTY_GETSET_FN(sp1core_echo_sample_rate_prop,
    sp1core_echo_get_sample_rate, NULL);
MP_PROPERTY_GETSET_FN(sp1core_echo_bits_per_sample_prop,
    sp1core_echo_get_bits_per_sample, NULL);
MP_PROPERTY_GETSET_FN(sp1core_echo_channel_count_prop,
    sp1core_echo_get_channel_count, NULL);
MP_PROPERTY_GETSET_FN(sp1core_echo_playing_prop,
    sp1core_echo_get_playing, NULL);
MP_PROPERTY_GETSET_FN(sp1core_echo_delay_ms_prop,
    sp1core_echo_get_delay_ms, sp1core_echo_set_delay_ms);
MP_PROPERTY_GETSET_FN(sp1core_echo_decay_prop,
    sp1core_echo_get_decay, sp1core_echo_set_decay);
MP_PROPERTY_GETSET_FN(sp1core_echo_mix_prop,
    sp1core_echo_get_mix, sp1core_echo_set_mix);

// --- constructor --------------------------------------------------------------

static mp_obj_t sp1core_echo_make_new(const mp_obj_type_t *type, size_t n_args, size_t n_kw, const mp_obj_t *all_args) {
    enum { ARG_delay_ms, ARG_decay, ARG_mix };
    static const mp_arg_t allowed_args[] = {
        { MP_QSTR_delay_ms, MP_ARG_OBJ, {.u_obj = MP_OBJ_NULL} },
        { MP_QSTR_decay,    MP_ARG_OBJ, {.u_obj = MP_OBJ_NULL} },
        { MP_QSTR_mix,      MP_ARG_OBJ, {.u_obj = MP_OBJ_NULL} },
    };
    mp_arg_val_t args[MP_ARRAY_SIZE(allowed_args)];
    mp_arg_parse_all_kw_array(n_args, n_kw, all_args, MP_ARRAY_SIZE(allowed_args), allowed_args, args);

    sp1core_echo_obj_t *self = mp_obj_malloc(sp1core_echo_obj_t, type);

    self->base.bits_per_sample = 16;
    self->base.samples_signed = 1;
    self->base.channel_count = 2;
    self->base.sample_rate = SP1CORE_SAMPLE_RATE;
    self->base.single_buffer = false;
    self->base.max_buffer_length = SP1CORE_BUFFER_LEN;

    self->last_buf_idx = 1;
    self->sample = MP_OBJ_NULL;
    self->sample_remaining = NULL;
    self->sample_remaining_len = 0;
    self->loop = false;
    self->more_data = false;
    self->write_pos = 0;

    self->delay_ms = args[ARG_delay_ms].u_obj == MP_OBJ_NULL ? 300.0f : mp_obj_get_float(args[ARG_delay_ms].u_obj);
    self->decay = args[ARG_decay].u_obj == MP_OBJ_NULL ? 0.5f : mp_obj_get_float(args[ARG_decay].u_obj);
    self->mix = args[ARG_mix].u_obj == MP_OBJ_NULL ? 0.35f : mp_obj_get_float(args[ARG_mix].u_obj);
    self->echo_len_frames = 0;
    echo_recalc(self);
    memset(echo_arena, 0, self->echo_len_frames * 4);

    return MP_OBJ_FROM_PTR(self);
}

// --- type + module registration ---------------------------------------------

static const mp_rom_map_elem_t sp1core_echo_locals_dict_table[] = {
    { MP_ROM_QSTR(MP_QSTR_play),          MP_ROM_PTR(&sp1core_echo_play_obj) },
    { MP_ROM_QSTR(MP_QSTR_stop),          MP_ROM_PTR(&sp1core_echo_stop_obj) },
    { MP_ROM_QSTR(MP_QSTR_playing),       MP_ROM_PTR(&sp1core_echo_playing_prop) },
    { MP_ROM_QSTR(MP_QSTR_sample_rate),   MP_ROM_PTR(&sp1core_echo_sample_rate_prop) },
    { MP_ROM_QSTR(MP_QSTR_bits_per_sample), MP_ROM_PTR(&sp1core_echo_bits_per_sample_prop) },
    { MP_ROM_QSTR(MP_QSTR_channel_count), MP_ROM_PTR(&sp1core_echo_channel_count_prop) },
    { MP_ROM_QSTR(MP_QSTR_delay_ms),      MP_ROM_PTR(&sp1core_echo_delay_ms_prop) },
    { MP_ROM_QSTR(MP_QSTR_decay),         MP_ROM_PTR(&sp1core_echo_decay_prop) },
    { MP_ROM_QSTR(MP_QSTR_mix),           MP_ROM_PTR(&sp1core_echo_mix_prop) },
};
static MP_DEFINE_CONST_DICT(sp1core_echo_locals_dict, sp1core_echo_locals_dict_table);

MP_DEFINE_CONST_OBJ_TYPE(
    sp1core_echo_type,
    MP_QSTR_Echo,
    MP_TYPE_FLAG_HAS_SPECIAL_ACCESSORS,
    make_new, sp1core_echo_make_new,
    locals_dict, &sp1core_echo_locals_dict,
    protocol, &sp1core_echo_proto
    );

static const mp_rom_map_elem_t sp1core_module_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_sp1core) },
    { MP_ROM_QSTR(MP_QSTR_Echo),     MP_ROM_PTR(&sp1core_echo_type) },
    { MP_ROM_QSTR(MP_QSTR_pcm_buffer), MP_ROM_PTR(&sp1core_pcm_buffer_obj) },
    { MP_ROM_QSTR(MP_QSTR_CHUNK_BYTES), MP_ROM_INT(SP1CORE_CHUNK_BYTES) },
    { MP_ROM_QSTR(MP_QSTR_BANKS),    MP_ROM_INT(SP1CORE_BANKS) },
    { MP_ROM_QSTR(MP_QSTR_STEMS),    MP_ROM_INT(SP1CORE_STEMS) },
};
static MP_DEFINE_CONST_DICT(sp1core_module_globals, sp1core_module_globals_table);

const mp_obj_module_t sp1core_user_cmodule = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&sp1core_module_globals,
};

MP_REGISTER_MODULE(MP_QSTR_sp1core, sp1core_user_cmodule);
