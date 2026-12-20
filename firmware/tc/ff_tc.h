#ifndef FF_TC_H
#define FF_TC_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define FF_TC_FRAME_LEN 52u

enum ff_tc_kind {
    FF_KIND_START = 0, FF_KIND_WAYPOINT = 1, FF_KIND_CONE = 2,
    FF_KIND_RAMP = 3, FF_KIND_BUMPS = 4, FF_KIND_GRASS = 5,
    FF_KIND_GLIDE = 6, FF_KIND_LANDING = 7, FF_KIND_DETOUR = 8,
    FF_KIND_FINISH = 9
};

enum ff_tc_phase {
    FF_PHASE_READY = 0, FF_PHASE_GROUND = 1, FF_PHASE_TAKEOFF = 2,
    FF_PHASE_GLIDE = 3, FF_PHASE_LANDING = 4, FF_PHASE_FAILED = 5,
    FF_PHASE_FINISHED = 6
};

/* Decoded values, never a packed view of the UART buffer. */
typedef struct {
    uint16_t seq, index;
    uint32_t time_ms;
    int32_t x_mm, y_mm, z_mm;
    uint32_t distance_mm;
    int32_t speed_mm_s, yaw_rate_cdeg_s, accel_mm_s2;
    int16_t yaw_cdeg, pitch_cdeg, roll_cdeg;
    uint8_t kind, phase;
    bool gps_valid;
} ff_tc_sample_t;

/* Zero-initialize one parser per UART. Call from one task per instance. */
typedef struct {
    uint8_t data[FF_TC_FRAME_LEN];
    uint8_t used;
    uint32_t rejected; /* Complete candidates with bad CRC or invalid values. */
} ff_tc_rx_t;

/* Feed bytes in receive order. Only a true return writes to *out. */
bool ff_tc_push(ff_tc_rx_t *rx, uint8_t byte, ff_tc_sample_t *out);

/* CCITT-FALSE, shared by both directions. */
uint16_t ff_tc_crc16(const uint8_t *bytes, size_t size);

#ifdef __cplusplus
}
#endif
#endif
