#include "ff_tc.h"

#include <string.h>

static uint16_t read_u16(const uint8_t *p)
{
    return (uint16_t)((uint16_t)p[0] | ((uint16_t)p[1] << 8));
}

static uint32_t read_u32(const uint8_t *p)
{
    return (uint32_t)read_u16(p) | ((uint32_t)read_u16(p + 2) << 16);
}

/* Decode two's complement without out-of-range unsigned-to-signed casts. */
static int16_t read_i16(const uint8_t *p)
{
    uint16_t u = read_u16(p);
    return u <= INT16_MAX ? (int16_t)u : (int16_t)(-1 - (int16_t)(UINT16_MAX - u));
}

static int32_t read_i32(const uint8_t *p)
{
    uint32_t u = read_u32(p);
    return u <= INT32_MAX ? (int32_t)u : -1 - (int32_t)(UINT32_MAX - u);
}

uint16_t ff_tc_crc16(const uint8_t *p, size_t n)
{
    uint16_t crc = 0xffffu;
    while (n-- != 0u) {
        crc ^= (uint16_t)((uint16_t)*p++ << 8);
        for (unsigned int bit = 0; bit < 8u; ++bit) {
            uint16_t poly = (crc & 0x8000u) != 0u ? 0x1021u : 0u;
            crc = (uint16_t)((crc << 1) ^ poly);
        }
    }
    return crc;
}

static bool decode(const uint8_t *p, ff_tc_sample_t *out)
{
    if (p[46] > FF_KIND_FINISH || p[47] > FF_PHASE_FINISHED ||
        p[48] > 1u || p[49] != 0u || ff_tc_crc16(p, 50) != read_u16(p + 50)) {
        return false;
    }
    out->seq = read_u16(p + 4);
    out->index = read_u16(p + 6);
    out->time_ms = read_u32(p + 8);
    out->x_mm = read_i32(p + 12);
    out->y_mm = read_i32(p + 16);
    out->z_mm = read_i32(p + 20);
    out->distance_mm = read_u32(p + 24);
    out->speed_mm_s = read_i32(p + 28);
    out->yaw_rate_cdeg_s = read_i32(p + 32);
    out->accel_mm_s2 = read_i32(p + 36);
    out->yaw_cdeg = read_i16(p + 40);
    out->pitch_cdeg = read_i16(p + 42);
    out->roll_cdeg = read_i16(p + 44);
    out->kind = p[46];
    out->phase = p[47];
    out->gps_valid = p[48] != 0u;
    return true;
}

bool ff_tc_push(ff_tc_rx_t *rx, uint8_t byte, ff_tc_sample_t *out)
{
    static const uint8_t header[] = {0xa5u, 0x5au, 1u, FF_TC_FRAME_LEN};
    rx->data[rx->used++] = byte;
    if (rx->used == FF_TC_FRAME_LEN) {
        if (decode(rx->data, out)) {
            rx->used = 0;
            return true;
        }
        ++rx->rejected;
    } else if (rx->used > sizeof header || byte == header[rx->used - 1u]) {
        return false;
    }

    /* A dropped byte may have pulled part of the next header into this frame.
     * Keep the longest suffix starting with a full or partial header. */
    for (size_t i = 1; i < rx->used; ++i) {
        size_t n = rx->used - i;
        size_t prefix = n < sizeof header ? n : sizeof header;
        if (memcmp(rx->data + i, header, prefix) == 0) {
            memmove(rx->data, rx->data + i, n);
            rx->used = (uint8_t)n;
            return false;
        }
    }
    rx->used = 0;
    return false;
}
