/* Minimal LADSPA-style mono gain plug-in for the ABI in src/compat.rs.
 *
 * cc -std=c11 -shared -fPIC -o examples/plugins/libgain_ladspa.so examples/plugins/gain_ladspa.c
 * nm -D examples/plugins/libgain_ladspa.so | grep ladspa_descriptor
 *
 * On 32-bit x86, align the uint64_t fields of LadspaDescriptor to 8 bytes so
 * the C layout matches Rust's #[repr(C)] layout.
 */

#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

#if defined(_WIN32)
#define SG_LADSPA_EXPORT __declspec(dllexport)
#else
#define SG_LADSPA_EXPORT __attribute__((visibility("default")))
#endif

#define SG_LADSPA_PORT_INPUT 1u
#define SG_LADSPA_PORT_OUTPUT 2u
#define SG_LADSPA_PORT_CONTROL 4u
#define SG_LADSPA_PORT_AUDIO 8u
#define SG_GAIN_UNIQUE_ID 9999u

typedef struct LadspaPortDescriptor {
    const char *name;
    const char *description;
    uint32_t port_type;
    uint32_t direction;
    float default_value;
    float lower_bound;
    float upper_bound;
} LadspaPortDescriptor;

typedef void *(*LadspaInstantiateFn)(uint32_t sample_rate, uint64_t unique_id);
typedef void (*LadspaConnectPortFn)(void *handle, uint64_t port, float *location);
typedef void (*LadspaVoidFn)(void *handle);
typedef void (*LadspaRunFn)(void *handle, uint64_t sample_count);

typedef struct LadspaDescriptor {
    uint32_t unique_id;
    const char *label;
    const char *name;
    const char *maker;
    const char *copyright;
    uint64_t port_count;
    const LadspaPortDescriptor *const *ports;
    LadspaInstantiateFn instantiate;
    LadspaConnectPortFn connect_port;
    LadspaVoidFn activate;
    LadspaRunFn run;
    LadspaVoidFn deactivate;
    LadspaVoidFn cleanup;
} LadspaDescriptor;

typedef struct GainInstance {
    float *input;
    float *output;
    float *gain;
} GainInstance;

static const LadspaPortDescriptor port_input = {
    "Input", "Mono audio input", SG_LADSPA_PORT_AUDIO, SG_LADSPA_PORT_INPUT, 0.0f, 0.0f, 0.0f
};
static const LadspaPortDescriptor port_output = {
    "Output", "Mono audio output", SG_LADSPA_PORT_AUDIO, SG_LADSPA_PORT_OUTPUT, 0.0f, 0.0f, 0.0f
};
static const LadspaPortDescriptor port_gain = {
    "Gain", "Linear amplitude gain", SG_LADSPA_PORT_CONTROL, SG_LADSPA_PORT_INPUT, 1.0f, 0.0f, 2.0f
};

static const LadspaPortDescriptor *const ports[] = {
    &port_input, &port_output, &port_gain
};

static void *gain_instantiate(uint32_t sample_rate, uint64_t unique_id)
{
    (void)sample_rate;
    if (unique_id != SG_GAIN_UNIQUE_ID) {
        return NULL;
    }
    return calloc(1, sizeof(GainInstance));
}

static void gain_connect_port(void *handle, uint64_t port, float *location)
{
    GainInstance *inst = (GainInstance *)handle;
    if (inst == NULL) {
        return;
    }
    switch (port) {
    case 0: inst->input = location; break;
    case 1: inst->output = location; break;
    case 2: inst->gain = location; break;
    default: break;
    }
}

static void gain_activate(void *handle)
{
    (void)handle;
}

static void gain_run(void *handle, uint64_t sample_count)
{
    GainInstance *inst = (GainInstance *)handle;
    if (inst == NULL || inst->input == NULL || inst->output == NULL) {
        return;
    }
    float gain = inst->gain != NULL ? *inst->gain : 1.0f;
    for (uint64_t i = 0; i < sample_count; i++) {
        inst->output[i] = inst->input[i] * gain;
    }
}

static void gain_deactivate(void *handle)
{
    (void)handle;
}

static void gain_cleanup(void *handle)
{
    free(handle);
}

static const LadspaDescriptor descriptor = {
    SG_GAIN_UNIQUE_ID,
    "sg_gain",
    "SoundGiraffe Mono Gain",
    "SoundGiraffe",
    "MIT OR Apache-2.0",
    3u,
    ports,
    gain_instantiate,
    gain_connect_port,
    gain_activate,
    gain_run,
    gain_deactivate,
    gain_cleanup
};

SG_LADSPA_EXPORT const LadspaDescriptor *ladspa_descriptor(uint64_t index)
{
    return index == 0 ? &descriptor : NULL;
}
