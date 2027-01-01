/* SoundGiraffe native plugin API, ABI version 1.
 *
 * Include this header and export `soundgiraffe_plugin_entry` from a shared
 * library (.so on Linux, .dylib on macOS, .dll on Windows). The host passes
 * borrowed UTF-8 track views and a caller-owned output buffer; never return
 * pointers to memory allocated by the plugin's C runtime.
 */

#ifndef SOUNDGIRAFFE_PLUGIN_H
#define SOUNDGIRAFFE_PLUGIN_H

#include <stddef.h>
#include <stdint.h>
#include <string.h>

#define SG_PLUGIN_ABI_VERSION 1u
#define SG_PLUGIN_MAX_OUTPUT 65536u

#if defined(_WIN32)
#  define SG_EXPORT __declspec(dllexport)
#else
#  define SG_EXPORT __attribute__((visibility("default")))
#endif

#ifdef __cplusplus
extern "C" {
#endif

typedef struct sg_track_view {
    const char *path;
    const char *title;
    const char *artist;
    const char *album;
    const char *genre;
    uint8_t rating;
} sg_track_view;

typedef int (*sg_plugin_run_fn)(
    const sg_track_view *tracks,
    size_t count,
    uint8_t *out_buf,
    size_t cap
);

typedef struct sg_plugin_descriptor {
    uint32_t abi_version;
    const char *name;
    const char *version;
    sg_plugin_run_fn run;
} sg_plugin_descriptor;

/* Every plugin must export this symbol with C linkage. */
SG_EXPORT const sg_plugin_descriptor *soundgiraffe_plugin_entry(void);

#ifdef __cplusplus
}
#endif

/* Bounded line writer: returns 1 on success, 0 if the buffer is full.
 * The buffer is NUL-terminated on success so the host can read UTF-8 lines. */
static inline int sg_plugin_emit(uint8_t *buf, size_t cap, size_t *offset, const char *line) {
    if (!buf || !offset || !line || cap == 0 || *offset >= cap - 1) {
        return 0;
    }
    size_t len = strlen(line);
    if (len > cap - 1 - *offset) {
        len = cap - 1 - *offset;
    }
    memcpy(buf + *offset, line, len);
    *offset += len;
    buf[*offset] = 0;
    if (*offset + 1 < cap) {
        buf[(*offset)++] = '\n';
        buf[*offset] = 0;
    }
    return 1;
}

#endif /* SOUNDGIRAFFE_PLUGIN_H */
