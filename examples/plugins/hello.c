/* Portable native SoundGiraffe plugin (ABI version 1).
 *
 * Linux:   cc -std=c11 -Iinclude -fPIC -shared -O2 examples/plugins/hello.c -o examples/plugins/hello_plugin.so
 * macOS:   cc -std=c11 -Iinclude -fPIC -dynamiclib -O2 examples/plugins/hello.c -o examples/plugins/hello_plugin.dylib
 * Windows: cl /LD /O2 /Iinclude examples\plugins\hello.c /Fe:examples\plugins\hello_plugin.dll
 */

#include "soundgiraffe_plugin.h"

#include <stdio.h>

static int hello_run(const sg_track_view *tracks, size_t count,
                     uint8_t *out_buf, size_t cap)
{
    if (cap == 0 || (count > 0 && tracks == NULL)) {
        return -1;
    }

    size_t rated = 0;
    for (size_t i = 0; i < count; i++) {
        if (tracks[i].rating >= 4) {
            rated++;
        }
    }

    size_t offset = 0;
    char summary[96];
    snprintf(summary, sizeof(summary), "%zu track(s), %zu rated 4+", count, rated);
    if (!sg_plugin_emit(out_buf, cap, &offset, "hello from the native C plugin")
        || !sg_plugin_emit(out_buf, cap, &offset, summary)) {
        return -1;
    }
    return (int)offset;
}

static const sg_plugin_descriptor descriptor = {
    SG_PLUGIN_ABI_VERSION,
    "Hello Native",
    "0.1.0",
    hello_run,
};

SG_EXPORT const sg_plugin_descriptor *soundgiraffe_plugin_entry(void)
{
    return &descriptor;
}
