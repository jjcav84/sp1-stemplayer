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

extern const mp_obj_type_t sp1fx_type;

static const mp_rom_map_elem_t sp1core_module_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_sp1core) },
    { MP_ROM_QSTR(MP_QSTR_FX),       MP_ROM_PTR(&sp1fx_type) },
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
