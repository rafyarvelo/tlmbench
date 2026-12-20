/* Tier 4 of the decoder plugin guide (docs/developers/decoder-plugins.md): a native decoder in C, against
 * crates/plugin/include/tlmbench_plugin.h. It reads the decoder template's made-up DEMO format, so it can be read side
 * by side with plugins/template-decoder: the bytes `DEMO`, a u32 record count (0xFFFFFFFF while still being written),
 * then records of `u64 time (µs)`, `f32 volts`, `i16 status`, little-endian.
 *
 * A native plugin runs in the app with the user's rights: it opens the file itself, by path. It follows a file still
 * being written (tlm_follows_growth): tlm_next returning 0 means "nothing more for now", and the next call looks at
 * the file's length again.
 *
 * Build (see README.md beside it for macOS and Windows):
 *   cc -shared -fPIC -O2 -I ../../../crates/plugin/include -o libdemo_native.so demo_native.c
 */
#define _FILE_OFFSET_BITS 64 /* files over 2 GB on 32-bit `off_t` systems */
#define _POSIX_C_SOURCE 200809L
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "tlmbench_plugin.h"

#if defined(_WIN32)
#define EXPORT __declspec(dllexport)
/* `long` is 32 bits on Windows: seek with 64-bit offsets */
#define SEEK64 _fseeki64
#define TELL64 _ftelli64
#else
#define EXPORT __attribute__((visibility("default")))
#define SEEK64 fseeko
#define TELL64 ftello
#endif

#define HEADER 8
#define RECORD 14
/* Rows handed over at most per tlm_next; the host asks for up to 65536. */
#define CHUNK 4096

#define S(text) ((tlm_str){text, sizeof(text) - 1})

static const tlm_channel CHANNELS[2] = {
    {S("volts"), S("V"), 8 /* f32 */},
    {S("status"), {"", 0} /* no unit */, 1 /* i16 */},
};

typedef struct {
    FILE *file;
    uint64_t declared; /* the record count the header gives */
    uint64_t next_row;
    /* this chunk's buffers: they stay valid until the next call on the session, as the header asks */
    int64_t time[CHUNK];
    float volts[CHUNK];
    int16_t status[CHUNK];
    const void *columns[2];
    char error[128];
} session;

static uint64_t le(const uint8_t *b, int n) {
    uint64_t v = 0;
    for (int k = n - 1; k >= 0; k--) v = (v << 8) | b[k];
    return v;
}

EXPORT uint32_t tlm_abi(void) { return TLM_ABI; }

EXPORT void tlm_describe(tlm_about *out) {
    out->name = S("demo-native");
    out->version = S("0.1.0");
    out->description = S("The template's DEMO format, decoded by a native C plugin");
    out->files = S("*.demo"); /* several patterns: "*.demo;*.dmo" */
}

EXPORT int32_t tlm_sniff(const uint8_t *head, size_t len, tlm_str file_name) {
    (void)file_name;
    return len >= 4 && memcmp(head, "DEMO", 4) == 0;
}

EXPORT void *tlm_open(tlm_str path, tlm_schema *schema, tlm_str *error) {
    static const char not_demo[] = "not a DEMO file";
    static const char no_open[] = "the file can't be opened";
    /* the path isn't NUL-terminated: copy it */
    char *p = malloc(path.len + 1);
    if (!p) return NULL;
    memcpy(p, path.ptr, path.len);
    p[path.len] = 0;
    FILE *f = fopen(p, "rb");
    free(p);
    if (!f) {
        *error = (tlm_str){no_open, sizeof(no_open) - 1};
        return NULL;
    }
    uint8_t head[HEADER];
    if (fread(head, 1, HEADER, f) != HEADER || memcmp(head, "DEMO", 4) != 0) {
        fclose(f);
        *error = (tlm_str){not_demo, sizeof(not_demo) - 1};
        return NULL;
    }
    session *s = calloc(1, sizeof *s);
    if (!s) {
        fclose(f);
        return NULL;
    }
    s->file = f;
    s->declared = le(head + 4, 4);
    s->columns[0] = s->volts;
    s->columns[1] = s->status;
    schema->channels = CHANNELS;
    schema->n_channels = 2;
    schema->timed = 1;
    return s;
}

EXPORT int32_t tlm_next(void *ptr, uint32_t max_rows, tlm_chunk *out, tlm_str *error) {
    session *s = ptr;
    /* the file's length now: a growing file has more of it on a later call. Trust the length over the header. */
    if (SEEK64(s->file, 0, SEEK_END) != 0) goto failed;
    long long len = (long long)TELL64(s->file);
    if (len < HEADER) goto failed;
    uint64_t whole = ((uint64_t)len - HEADER) / RECORD;
    uint64_t rows = whole < s->declared ? whole : s->declared;
    uint64_t n = rows - s->next_row;
    if (n > max_rows) n = max_rows;
    if (n > CHUNK) n = CHUNK;
    if (n == 0) return 0; /* the end, or the end for now */
    if (SEEK64(s->file, (long long)(HEADER + s->next_row * RECORD), SEEK_SET) != 0) goto failed;
    for (uint64_t i = 0; i < n; i++) {
        uint8_t r[RECORD];
        if (fread(r, 1, RECORD, s->file) != RECORD) goto failed;
        uint32_t bits = (uint32_t)le(r + 8, 4);
        s->time[i] = (int64_t)le(r, 8) * 1000; /* µs to ns */
        memcpy(&s->volts[i], &bits, 4);
        s->status[i] = (int16_t)le(r + 12, 2);
    }
    s->next_row += n;
    out->rows = n;
    out->time = s->time;
    out->columns = s->columns;
    return 1;
failed:
    snprintf(s->error, sizeof s->error, "reading record %llu failed", (unsigned long long)s->next_row);
    *error = (tlm_str){s->error, strlen(s->error)};
    return -1;
}

EXPORT int32_t tlm_follows_growth(void) { return 1; }

EXPORT void tlm_close(void *ptr) {
    session *s = ptr;
    if (!s) return;
    fclose(s->file);
    free(s);
}
