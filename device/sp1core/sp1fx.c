// sp1fx — the fused performance node: swept lowpass + crusher + dub echo in
// ONE pass.
//
// The stock chain (audiofilters.Filter -> sp1core.Echo -> out) traverses every
// buffer once per node, each traversal carrying its own copy logic, buffer
// juggling, and CPU overhead. The fused node walks each frame once: filter,
// crossfade, crush, crossfade, echo write+read, crossfade — nothing else
// moves.
//
// The crusher is bit truncation plus fractional sample-and-hold decimation,
// placed after the filter and before the echo write: the grit is in the
// material, repeats included — the SP-1200 truth.
//
// Filter math is float (biquads want the dynamic range); echo and crush math
// are integer. Fixed format stereo 48k s16.

#include "py/runtime.h"
#include "py/obj.h"
#include "py/objproperty.h"
#include <string.h>
#include <math.h>

#include "shared-module/audiocore/__init__.h"

#define SP1FX_RATE        48000
#define SP1FX_BUFFER_LEN  2048

#define SP1FX_ECHO_ARENA  (40 * 1024)
#define SP1FX_MAX_FRAMES  (SP1FX_ECHO_ARENA / 4)

static uint8_t fx_echo_arena[SP1FX_ECHO_ARENA] __attribute__((aligned(4)));
static uint8_t fx_dma_buf[2][SP1FX_BUFFER_LEN] __attribute__((aligned(4)));

typedef struct {
    audiosample_base_t base;

    uint8_t last_buf_idx;

    mp_obj_t sample;
    uint8_t *sample_remaining;
    uint32_t sample_remaining_len;
    bool loop;
    bool more_data;

    // biquad lowpass, transposed direct form II, stereo
    float b0, b1, b2, a1, a2;
    float z1l, z2l, z1r, z2r;
    float frequency;
    float q;
    float filter_mix;

    // crusher — bit reduction + sample-rate decimation. chain placement is
    // after the filter, before the echo write: the grit is IN the material,
    // repeats included — the SP-1200 truth. hold_l/hold_r are the
    // sample-and-hold pair; crush_accum is the fractional decimation phase.
    uint16_t crush_mask;
    uint8_t crush_bits;
    float crush_div;
    float crush_accum;
    float crush_mix;
    int16_t hold_l;
    int16_t hold_r;

    // echo
    uint32_t echo_len_frames;
    uint32_t write_pos;
    float delay_ms;
    float decay;
    float echo_mix;
} sp1fx_obj_t;

static void sp1fx_compute_coeffs(sp1fx_obj_t *self) {
    float f = self->frequency;
    if (f < 20.0f) {
        f = 20.0f;
    }
    if (f > 20000.0f) {
        f = 20000.0f;
    }
    float q = self->q;
    if (q < 0.1f) {
        q = 0.1f;
    }
    float w0 = 2.0f * (float)M_PI * f / SP1FX_RATE;
    float cw0 = cosf(w0);
    float sw0 = sinf(w0);
    float alpha = sw0 / (2.0f * q);
    float a0 = 1.0f + alpha;
    self->b0 = ((1.0f - cw0) * 0.5f) / a0;
    self->b1 = (1.0f - cw0) / a0;
    self->b2 = self->b0;
    self->a1 = (-2.0f * cw0) / a0;
    self->a2 = (1.0f - alpha) / a0;
}

static void sp1fx_echo_recalc(sp1fx_obj_t *self) {
    float frames = self->delay_ms * 0.001f * SP1FX_RATE;
    if (frames < 64.0f) {
        frames = 64.0f;
    }
    if (frames > SP1FX_MAX_FRAMES) {
        frames = SP1FX_MAX_FRAMES;
    }
    uint32_t newlen = (uint32_t)frames;
    if (newlen < self->echo_len_frames) {
        memset(fx_echo_arena + newlen * 4, 0, (self->echo_len_frames - newlen) * 4);
    }
    self->echo_len_frames = newlen;
    if (self->write_pos >= newlen) {
        self->write_pos = 0;
    }
}

// --- audiosample protocol ---------------------------------------------------

static void sp1fx_reset_buffer(mp_obj_t obj_in, bool single_channel_output, uint8_t channel) {
    memset(fx_dma_buf[0], 0, SP1FX_BUFFER_LEN);
    memset(fx_dma_buf[1], 0, SP1FX_BUFFER_LEN);
}

static audioio_get_buffer_result_t sp1fx_get_buffer(mp_obj_t obj_in,
    bool single_channel_output, uint8_t channel,
    uint8_t **buffer, uint32_t *buffer_length) {

    sp1fx_obj_t *self = MP_OBJ_TO_PTR(obj_in);
    self->last_buf_idx = !self->last_buf_idx;
    int16_t *out = (int16_t *)fx_dma_buf[self->last_buf_idx];
    const uint32_t out_frames = SP1FX_BUFFER_LEN / 4;

    // pull dry audio from the source straight into the output buffer
    uint32_t frames_done = 0;
    while (frames_done < out_frames) {
        if (self->sample_remaining_len < 2) {
            if (self->sample == MP_OBJ_NULL) {
                memset(&out[frames_done * 2], 0, (out_frames - frames_done) * 4);
                frames_done = out_frames;
                break;
            }
            if (!self->more_data) {
                if (self->loop) {
                    audiosample_reset_buffer(self->sample, false, 0);
                } else {
                    memset(&out[frames_done * 2], 0, (out_frames - frames_done) * 4);
                    frames_done = out_frames;
                    break;
                }
            }
            audioio_get_buffer_result_t r = audiosample_get_buffer(self->sample, false, 0,
                &self->sample_remaining, &self->sample_remaining_len);
            self->sample_remaining_len /= 2;
            self->more_data = (r == GET_BUFFER_MORE_DATA);
            if (self->sample_remaining_len < 2 && !self->more_data) {
                memset(&out[frames_done * 2], 0, (out_frames - frames_done) * 4);
                frames_done = out_frames;
                break;
            }
        }
        uint32_t avail_frames = self->sample_remaining_len / 2;
        uint32_t want = out_frames - frames_done;
        uint32_t n = avail_frames < want ? avail_frames : want;
        if (n == 0) {
            memset(&out[frames_done * 2], 0, (out_frames - frames_done) * 4);
            frames_done = out_frames;
            break;
        }
        memcpy(&out[frames_done * 2], self->sample_remaining, n * 4);
        self->sample_remaining += n * 4;
        self->sample_remaining_len -= n * 2;
        frames_done += n;
    }

    // one pass: filter -> filter crossfade -> echo write/read -> echo crossfade
    int16_t *line = (int16_t *)fx_echo_arena;
    uint32_t len = self->echo_len_frames;
    if (len < 2) {
        len = 2;
    }
    int32_t fb_q = (int32_t)(self->decay * 32768.0f);
    int32_t emix_q = (int32_t)(self->echo_mix * 32768.0f);
    int32_t cmix_q = (int32_t)(self->crush_mix * 32768.0f);
    float fmix = self->filter_mix;
    float b0 = self->b0, b1 = self->b1, b2 = self->b2, a1 = self->a1, a2 = self->a2;
    float z1l = self->z1l, z2l = self->z2l, z1r = self->z1r, z2r = self->z2r;
    uint16_t cmask = self->crush_mask;
    float cdiv = self->crush_div;
    float caccum = self->crush_accum;
    int32_t hl = self->hold_l;
    int32_t hr = self->hold_r;
    uint32_t wp = self->write_pos;
    uint32_t rp = wp + 1;
    if (rp >= len) {
        rp = 0;
    }

    for (uint32_t f = 0; f < out_frames; f++) {
        // ---- filter stage, both channels, transposed DF-II
        float xl = (float)out[f * 2];
        float xr = (float)out[f * 2 + 1];

        float yl = b0 * xl + z1l;
        z1l = b1 * xl - a1 * yl + z2l;
        z2l = b2 * xl - a2 * yl;
        float yr = b0 * xr + z1r;
        z1r = b1 * xr - a1 * yr + z2r;
        z2r = b2 * xr - a2 * yr;

        // filter crossfade
        float fl = xl + (yl - xl) * fmix;
        float fr = xr + (yr - xr) * fmix;
        int32_t dl = (int32_t)fl;
        int32_t dr = (int32_t)fr;
        if (dl > 32767) {
            dl = 32767;
        } else if (dl < -32768) {
            dl = -32768;
        }
        if (dr > 32767) {
            dr = 32767;
        } else if (dr < -32768) {
            dr = -32768;
        }

        // ---- crush stage. fractional sample-and-hold: the accumulator
        // walks at one tick per frame and refreshes the held pair each time
        // it crosses the divisor, so div 1.843 yields the true 26.04 kHz
        // SP-1200 rate at 48k. bit reduction is low-bit truncation in the
        // two's complement domain — the classic cheap-crusher behavior, part
        // of the sound. at bits 16 the mask is all ones, naturally bypassed.
        caccum += 1.0f;
        if (caccum >= cdiv) {
            caccum -= cdiv;
            hl = (int16_t)((uint16_t)dl & cmask);
            hr = (int16_t)((uint16_t)dr & cmask);
        }
        dl += ((hl - dl) * cmix_q) >> 15;
        dr += ((hr - dr) * cmix_q) >> 15;

        // ---- echo stage, integer
        int32_t el = line[rp * 2];
        int32_t er = line[rp * 2 + 1];

        int32_t wl = dl + ((el * fb_q) >> 15);
        int32_t wr = dr + ((er * fb_q) >> 15);
        if (wl > 32767) {
            wl = 32767;
        } else if (wl < -32768) {
            wl = -32768;
        }
        if (wr > 32767) {
            wr = 32767;
        } else if (wr < -32768) {
            wr = -32768;
        }
        line[wp * 2] = (int16_t)wl;
        line[wp * 2 + 1] = (int16_t)wr;

        int32_t ol = dl + (((el - dl) * emix_q) >> 15);
        int32_t orr = dr + (((er - dr) * emix_q) >> 15);
        if (ol > 32767) {
            ol = 32767;
        } else if (ol < -32768) {
            ol = -32768;
        }
        if (orr > 32767) {
            orr = 32767;
        } else if (orr < -32768) {
            orr = -32768;
        }
        out[f * 2] = (int16_t)ol;
        out[f * 2 + 1] = (int16_t)orr;

        wp++;
        if (wp >= len) {
            wp = 0;
        }
        rp++;
        if (rp >= len) {
            rp = 0;
        }
    }
    self->z1l = z1l;
    self->z2l = z2l;
    self->z1r = z1r;
    self->z2r = z2r;
    self->crush_accum = caccum;
    self->hold_l = (int16_t)hl;
    self->hold_r = (int16_t)hr;
    self->write_pos = wp;

    *buffer = fx_dma_buf[self->last_buf_idx];
    *buffer_length = SP1FX_BUFFER_LEN;
    return GET_BUFFER_MORE_DATA;
}

static const audiosample_p_t sp1fx_proto = {
    MP_PROTO_IMPLEMENT(MP_QSTR_protocol_audiosample)
    .reset_buffer = sp1fx_reset_buffer,
    .get_buffer = sp1fx_get_buffer,
};

// --- python-visible methods ---------------------------------------------------

static mp_obj_t sp1fx_play(mp_obj_t self_in, mp_obj_t sample) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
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
static MP_DEFINE_CONST_FUN_OBJ_2(sp1fx_play_obj, sp1fx_play);

static mp_obj_t sp1fx_stop(mp_obj_t self_in) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    self->sample = MP_OBJ_NULL;
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(sp1fx_stop_obj, sp1fx_stop);

static mp_obj_t sp1fx_get_playing(mp_obj_t self_in) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_bool(self->sample != MP_OBJ_NULL);
}

// identity
static mp_obj_t sp1fx_get_sample_rate(mp_obj_t self_in) {
    return MP_OBJ_NEW_SMALL_INT(SP1FX_RATE);
}
static mp_obj_t sp1fx_get_bits_per_sample(mp_obj_t self_in) {
    return MP_OBJ_NEW_SMALL_INT(16);
}
static mp_obj_t sp1fx_get_channel_count(mp_obj_t self_in) {
    return MP_OBJ_NEW_SMALL_INT(2);
}

// tunables
static mp_obj_t sp1fx_get_frequency(mp_obj_t self_in) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_float(self->frequency);
}
static mp_obj_t sp1fx_set_frequency(mp_obj_t self_in, mp_obj_t v) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    self->frequency = mp_obj_get_float(v);
    sp1fx_compute_coeffs(self);
    return mp_const_none;
}
static mp_obj_t sp1fx_get_q(mp_obj_t self_in) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_float(self->q);
}
static mp_obj_t sp1fx_set_q(mp_obj_t self_in, mp_obj_t v) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    self->q = mp_obj_get_float(v);
    sp1fx_compute_coeffs(self);
    return mp_const_none;
}
static mp_obj_t sp1fx_get_filter_mix(mp_obj_t self_in) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_float(self->filter_mix);
}
static mp_obj_t sp1fx_set_filter_mix(mp_obj_t self_in, mp_obj_t v) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    float m = mp_obj_get_float(v);
    self->filter_mix = m < 0.0f ? 0.0f : (m > 1.0f ? 1.0f : m);
    return mp_const_none;
}
static mp_obj_t sp1fx_get_delay_ms(mp_obj_t self_in) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_float(self->delay_ms);
}
static mp_obj_t sp1fx_set_delay_ms(mp_obj_t self_in, mp_obj_t v) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    self->delay_ms = mp_obj_get_float(v);
    sp1fx_echo_recalc(self);
    return mp_const_none;
}
static mp_obj_t sp1fx_get_decay(mp_obj_t self_in) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_float(self->decay);
}
static mp_obj_t sp1fx_set_decay(mp_obj_t self_in, mp_obj_t v) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    self->decay = mp_obj_get_float(v);
    return mp_const_none;
}
static mp_obj_t sp1fx_get_echo_mix(mp_obj_t self_in) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_float(self->echo_mix);
}
static mp_obj_t sp1fx_set_echo_mix(mp_obj_t self_in, mp_obj_t v) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    float m = mp_obj_get_float(v);
    self->echo_mix = m < 0.0f ? 0.0f : (m > 1.0f ? 1.0f : m);
    return mp_const_none;
}

static mp_obj_t sp1fx_get_crush_bits(mp_obj_t self_in) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return MP_OBJ_NEW_SMALL_INT(self->crush_bits);
}
static mp_obj_t sp1fx_set_crush_bits(mp_obj_t self_in, mp_obj_t v) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    mp_int_t b = mp_obj_get_int(v);
    if (b < 2) {
        b = 2;
    }
    if (b > 16) {
        b = 16;
    }
    self->crush_bits = (uint8_t)b;
    self->crush_mask = (uint16_t)(0xFFFFu << (16 - b));
    return mp_const_none;
}
static mp_obj_t sp1fx_get_crush_div(mp_obj_t self_in) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_float(self->crush_div);
}
static mp_obj_t sp1fx_set_crush_div(mp_obj_t self_in, mp_obj_t v) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    float d = mp_obj_get_float(v);
    if (d < 1.0f) {
        d = 1.0f;
    }
    if (d > 64.0f) {
        d = 64.0f;
    }
    self->crush_div = d;
    return mp_const_none;
}
static mp_obj_t sp1fx_get_crush_mix(mp_obj_t self_in) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    return mp_obj_new_float(self->crush_mix);
}
static mp_obj_t sp1fx_set_crush_mix(mp_obj_t self_in, mp_obj_t v) {
    sp1fx_obj_t *self = MP_OBJ_TO_PTR(self_in);
    float m = mp_obj_get_float(v);
    self->crush_mix = m < 0.0f ? 0.0f : (m > 1.0f ? 1.0f : m);
    return mp_const_none;
}

MP_PROPERTY_GETSET_FN(sp1fx_playing_prop, sp1fx_get_playing, NULL);
MP_PROPERTY_GETSET_FN(sp1fx_sample_rate_prop, sp1fx_get_sample_rate, NULL);
MP_PROPERTY_GETSET_FN(sp1fx_bits_per_sample_prop, sp1fx_get_bits_per_sample, NULL);
MP_PROPERTY_GETSET_FN(sp1fx_channel_count_prop, sp1fx_get_channel_count, NULL);
MP_PROPERTY_GETSET_FN(sp1fx_frequency_prop, sp1fx_get_frequency, sp1fx_set_frequency);
MP_PROPERTY_GETSET_FN(sp1fx_q_prop, sp1fx_get_q, sp1fx_set_q);
MP_PROPERTY_GETSET_FN(sp1fx_filter_mix_prop, sp1fx_get_filter_mix, sp1fx_set_filter_mix);
MP_PROPERTY_GETSET_FN(sp1fx_delay_ms_prop, sp1fx_get_delay_ms, sp1fx_set_delay_ms);
MP_PROPERTY_GETSET_FN(sp1fx_decay_prop, sp1fx_get_decay, sp1fx_set_decay);
MP_PROPERTY_GETSET_FN(sp1fx_echo_mix_prop, sp1fx_get_echo_mix, sp1fx_set_echo_mix);
MP_PROPERTY_GETSET_FN(sp1fx_crush_bits_prop, sp1fx_get_crush_bits, sp1fx_set_crush_bits);
MP_PROPERTY_GETSET_FN(sp1fx_crush_div_prop, sp1fx_get_crush_div, sp1fx_set_crush_div);
MP_PROPERTY_GETSET_FN(sp1fx_crush_mix_prop, sp1fx_get_crush_mix, sp1fx_set_crush_mix);

// --- constructor --------------------------------------------------------------

static mp_obj_t sp1fx_make_new(const mp_obj_type_t *type, size_t n_args, size_t n_kw, const mp_obj_t *all_args) {
    enum { ARG_frequency, ARG_q, ARG_delay_ms, ARG_decay, ARG_crush_bits, ARG_crush_div };
    static const mp_arg_t allowed_args[] = {
        { MP_QSTR_frequency,  MP_ARG_OBJ, {.u_obj = MP_OBJ_NULL} },
        { MP_QSTR_q,          MP_ARG_OBJ, {.u_obj = MP_OBJ_NULL} },
        { MP_QSTR_delay_ms,   MP_ARG_OBJ, {.u_obj = MP_OBJ_NULL} },
        { MP_QSTR_decay,      MP_ARG_OBJ, {.u_obj = MP_OBJ_NULL} },
        { MP_QSTR_crush_bits, MP_ARG_OBJ, {.u_obj = MP_OBJ_NULL} },
        { MP_QSTR_crush_div,  MP_ARG_OBJ, {.u_obj = MP_OBJ_NULL} },
    };
    mp_arg_val_t args[MP_ARRAY_SIZE(allowed_args)];
    mp_arg_parse_all_kw_array(n_args, n_kw, all_args, MP_ARRAY_SIZE(allowed_args), allowed_args, args);

    sp1fx_obj_t *self = mp_obj_malloc(sp1fx_obj_t, type);

    self->base.bits_per_sample = 16;
    self->base.samples_signed = 1;
    self->base.channel_count = 2;
    self->base.sample_rate = SP1FX_RATE;
    self->base.single_buffer = false;
    self->base.max_buffer_length = SP1FX_BUFFER_LEN;

    self->last_buf_idx = 1;
    self->sample = MP_OBJ_NULL;
    self->sample_remaining = NULL;
    self->sample_remaining_len = 0;
    self->loop = false;
    self->more_data = false;
    self->write_pos = 0;

    self->frequency = args[ARG_frequency].u_obj == MP_OBJ_NULL ? 14000.0f : mp_obj_get_float(args[ARG_frequency].u_obj);
    self->q = args[ARG_q].u_obj == MP_OBJ_NULL ? 1.1f : mp_obj_get_float(args[ARG_q].u_obj);
    self->z1l = self->z2l = self->z1r = self->z2r = 0.0f;
    sp1fx_compute_coeffs(self);
    self->filter_mix = 0.0f;

    self->delay_ms = args[ARG_delay_ms].u_obj == MP_OBJ_NULL ? 402.0f : mp_obj_get_float(args[ARG_delay_ms].u_obj);
    self->decay = args[ARG_decay].u_obj == MP_OBJ_NULL ? 0.42f : mp_obj_get_float(args[ARG_decay].u_obj);
    self->echo_mix = 0.0f;

    // crusher defaults — the SP-1200 truth: 12-bit truncation, 26.04 kHz
    // decimation (48k / 1.843), but mix zero until punched.
    mp_int_t cbits = args[ARG_crush_bits].u_obj == MP_OBJ_NULL ? 12 : mp_obj_get_int(args[ARG_crush_bits].u_obj);
    if (cbits < 2) {
        cbits = 2;
    }
    if (cbits > 16) {
        cbits = 16;
    }
    self->crush_bits = (uint8_t)cbits;
    self->crush_mask = (uint16_t)(0xFFFFu << (16 - cbits));
    self->crush_div = args[ARG_crush_div].u_obj == MP_OBJ_NULL ? 1.843f : mp_obj_get_float(args[ARG_crush_div].u_obj);
    if (self->crush_div < 1.0f) {
        self->crush_div = 1.0f;
    }
    self->crush_accum = 64.0f;  // first frame refreshes the held pair
    self->crush_mix = 0.0f;
    self->hold_l = 0;
    self->hold_r = 0;

    self->echo_len_frames = 0;
    sp1fx_echo_recalc(self);
    memset(fx_echo_arena, 0, self->echo_len_frames * 4);

    return MP_OBJ_FROM_PTR(self);
}

static const mp_rom_map_elem_t sp1fx_locals_dict_table[] = {
    { MP_ROM_QSTR(MP_QSTR_play),          MP_ROM_PTR(&sp1fx_play_obj) },
    { MP_ROM_QSTR(MP_QSTR_stop),          MP_ROM_PTR(&sp1fx_stop_obj) },
    { MP_ROM_QSTR(MP_QSTR_playing),       MP_ROM_PTR(&sp1fx_playing_prop) },
    { MP_ROM_QSTR(MP_QSTR_sample_rate),   MP_ROM_PTR(&sp1fx_sample_rate_prop) },
    { MP_ROM_QSTR(MP_QSTR_bits_per_sample), MP_ROM_PTR(&sp1fx_bits_per_sample_prop) },
    { MP_ROM_QSTR(MP_QSTR_channel_count), MP_ROM_PTR(&sp1fx_channel_count_prop) },
    { MP_ROM_QSTR(MP_QSTR_frequency),     MP_ROM_PTR(&sp1fx_frequency_prop) },
    { MP_ROM_QSTR(MP_QSTR_q),             MP_ROM_PTR(&sp1fx_q_prop) },
    { MP_ROM_QSTR(MP_QSTR_filter_mix),    MP_ROM_PTR(&sp1fx_filter_mix_prop) },
    { MP_ROM_QSTR(MP_QSTR_delay_ms),      MP_ROM_PTR(&sp1fx_delay_ms_prop) },
    { MP_ROM_QSTR(MP_QSTR_decay),         MP_ROM_PTR(&sp1fx_decay_prop) },
    { MP_ROM_QSTR(MP_QSTR_echo_mix),      MP_ROM_PTR(&sp1fx_echo_mix_prop) },
    { MP_ROM_QSTR(MP_QSTR_crush_bits),    MP_ROM_PTR(&sp1fx_crush_bits_prop) },
    { MP_ROM_QSTR(MP_QSTR_crush_div),     MP_ROM_PTR(&sp1fx_crush_div_prop) },
    { MP_ROM_QSTR(MP_QSTR_crush_mix),     MP_ROM_PTR(&sp1fx_crush_mix_prop) },
};
static MP_DEFINE_CONST_DICT(sp1fx_locals_dict, sp1fx_locals_dict_table);

MP_DEFINE_CONST_OBJ_TYPE(
    sp1fx_type,
    MP_QSTR_FX,
    MP_TYPE_FLAG_HAS_SPECIAL_ACCESSORS,
    make_new, sp1fx_make_new,
    locals_dict, &sp1fx_locals_dict,
    protocol, &sp1fx_proto
    );
