// The Rust core's C functions (rs/crates/ffi/src/c_api.rs). Bytes in, bytes out; every answer starts with 0, or 1 and
// an error message (rs/crates/ffi/src/wire.rs). Answers are Rust's to free with pothole_free.
#ifndef POTHOLE_H
#define POTHOLE_H

#include <stddef.h>
#include <stdint.h>

typedef struct {
    uint8_t *ptr;
    size_t len;
} PotholeBytes;

PotholeBytes pothole_call(uint32_t op, const uint8_t *input, size_t len);
void pothole_free(PotholeBytes bytes);

#endif
