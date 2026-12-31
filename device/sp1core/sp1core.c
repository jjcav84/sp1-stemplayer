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

extern const mp_obj_type_t sp1fx_type;
extern const mp_obj_type_t sp1rp_type;

static const mp_rom_map_elem_t sp1core_module_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_sp1core) },
    { MP_ROM_QSTR(MP_QSTR_FX),       MP_ROM_PTR(&sp1fx_type) },
    { MP_ROM_QSTR(MP_QSTR_RingPlayer), MP_ROM_PTR(&sp1rp_type) },
};
static MP_DEFINE_CONST_DICT(sp1core_module_globals, sp1core_module_globals_table);

const mp_obj_module_t sp1core_user_cmodule = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&sp1core_module_globals,
};

MP_REGISTER_MODULE(MP_QSTR_sp1core, sp1core_user_cmodule);
