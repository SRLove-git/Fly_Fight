#include "ff_feedback.h"

static bool valid_angle(int16_t v)
{
    return v >= -18000 && v <= 18000;
}

static bool valid(const ff_report_t *r)
{
    return r != NULL && (r->index < 512u || r->index == FF_UNKNOWN_INDEX) &&
           r->kind <= FF_KIND_FINISH && r->phase <= FF_PHASE_FINISHED &&
           r->speed_mm_s >= -200000 && r->speed_mm_s <= 200000 &&
           r->throttle_pm >= -1000 && r->throttle_pm <= 1000 && r->brake_pm <= 1000 &&
           valid_angle(r->yaw_cdeg) && valid_angle(r->pitch_cdeg) &&
           valid_angle(r->roll_cdeg) && valid_angle(r->steer_cdeg) &&
           valid_angle(r->flap_cdeg);
}

static void le16(uint8_t *dst, uint16_t x)
{
    dst[0] = (uint8_t)x;
    dst[1] = (uint8_t)(x >> 8);
}

static void le32(uint8_t *dst, uint32_t x)
{
    le16(dst, (uint16_t)x);
    le16(dst + 2, (uint16_t)(x >> 16));
}

size_t ff_feedback_binary(const ff_report_t *r, uint8_t *dst, size_t capacity)
{
    if (!valid(r) || dst == NULL || capacity < FF_REPORT_LEN) {
        return 0;
    }
    dst[0] = 0x5a;
    dst[1] = 0xa5;
    dst[2] = 1;
    dst[3] = FF_REPORT_LEN;
    le16(dst + 4, r->seq);
    le16(dst + 6, r->has_ref ? r->echo_seq : 0u);
    le32(dst + 8, r->time_ms);
    le32(dst + 12, r->has_ref ? r->echo_ms : 0u);
    le16(dst + 16, r->index);
    dst[18] = r->kind;
    dst[19] = r->phase;
    dst[20] = r->decision;
    dst[21] = (uint8_t)((r->has_ref ? 1u : 0u) | (r->position_valid ? 2u : 0u) |
                        (r->gps_valid ? 4u : 0u) | (r->failsafe ? 8u : 0u));
    le16(dst + 22, r->reason);
    le32(dst + 24, r->position_valid ? (uint32_t)r->x_mm : 0u);
    le32(dst + 28, r->position_valid ? (uint32_t)r->y_mm : 0u);
    le32(dst + 32, (uint32_t)r->z_mm);
    le32(dst + 36, (uint32_t)r->speed_mm_s);
    le16(dst + 40, (uint16_t)r->yaw_cdeg);
    le16(dst + 42, (uint16_t)r->pitch_cdeg);
    le16(dst + 44, (uint16_t)r->roll_cdeg);
    le16(dst + 46, (uint16_t)r->steer_cdeg);
    le16(dst + 48, (uint16_t)r->throttle_pm);
    le16(dst + 50, r->brake_pm);
    le16(dst + 52, (uint16_t)r->flap_cdeg);
    le16(dst + 54, r->battery_mv);
    le16(dst + 56, ff_tc_crc16(dst, 56));
    return FF_REPORT_LEN;
}

/* The longest default frame is under 200 bytes, even with all integer limits.
 * Requiring the full buffer avoids partial writes and large printf buffers. */
static void append_uint(uint8_t *dst, size_t *used, uint32_t value)
{
    uint8_t digits[10];
    size_t count = 0;
    do {
        digits[count++] = (uint8_t)('0' + value % 10u);
        value /= 10u;
    } while (value);
    while (count) {
        dst[(*used)++] = digits[--count];
    }
}

static void append_int(uint8_t *dst, size_t *used, int32_t value)
{
    dst[(*used)++] = ',';
    if (value < 0) {
        dst[(*used)++] = '-';
    }
    append_uint(dst, used, value < 0 ? 0u - (uint32_t)value : (uint32_t)value);
}

/* Decimal output in display units, including the sign of values in (-1, 0).
 * Scale must be a positive power of 10. No embedded printf float support needed. */
static void append_scaled(uint8_t *dst, size_t *used, int32_t value, uint32_t scale)
{
    uint32_t mag = value < 0 ? 0u - (uint32_t)value : (uint32_t)value;
    dst[(*used)++] = ',';
    if (value < 0) {
        dst[(*used)++] = '-';
    }
    append_uint(dst, used, mag / scale);
    mag %= scale;
    if (mag) {
        dst[(*used)++] = '.';
    }
    while (mag) {
        scale /= 10u;
        dst[(*used)++] = (uint8_t)('0' + mag / scale);
        mag %= scale;
    }
}

size_t ff_feedback_minimal(const ff_report_t *r, uint8_t *dst, size_t capacity)
{
    if (!valid(r) || dst == NULL || capacity < FF_SIMPLE_CAPACITY) {
        return 0;
    }
    dst[0] = '$'; dst[1] = 'D';
    size_t n = 2;
    append_int(dst, &n, r->seq);
    dst[n++] = ',';
    append_uint(dst, &n, r->time_ms);
    append_int(dst, &n, r->index);
    append_int(dst, &n, r->kind);
    append_int(dst, &n, r->phase);
    append_int(dst, &n, r->decision);
    append_scaled(dst, &n, r->speed_mm_s, 1000u);
    append_scaled(dst, &n, r->steer_cdeg, 100u);
    append_scaled(dst, &n, r->throttle_pm, 10u);
    dst[n++] = '\r';
    dst[n++] = '\n';
    return n;
}

size_t ff_feedback_text(const ff_report_t *r, uint8_t *dst, size_t capacity)
{
    static const char hex[] = "0123456789ABCDEF";
    if (!valid(r) || dst == NULL || capacity < FF_TEXT_CAPACITY) {
        return 0;
    }
    dst[0] = '$'; dst[1] = 'T'; dst[2] = 'C';
    size_t n = 3;
    append_int(dst, &n, r->seq);
    dst[n++] = ',';
    append_uint(dst, &n, r->time_ms);
    append_int(dst, &n, r->has_ref);
    append_int(dst, &n, r->has_ref ? r->echo_seq : 0);
    dst[n++] = ',';
    append_uint(dst, &n, r->has_ref ? r->echo_ms : 0u);
    append_int(dst, &n, r->index);
    append_int(dst, &n, r->kind);
    append_int(dst, &n, r->phase);
    append_int(dst, &n, r->decision);
    append_int(dst, &n, r->reason);
    append_int(dst, &n, r->position_valid);
    append_int(dst, &n, r->position_valid ? r->x_mm : 0);
    append_int(dst, &n, r->position_valid ? r->y_mm : 0);
    append_int(dst, &n, r->z_mm);
    append_int(dst, &n, r->speed_mm_s);
    append_int(dst, &n, r->yaw_cdeg);
    append_int(dst, &n, r->pitch_cdeg);
    append_int(dst, &n, r->roll_cdeg);
    append_int(dst, &n, r->steer_cdeg);
    append_int(dst, &n, r->throttle_pm);
    append_int(dst, &n, r->brake_pm);
    append_int(dst, &n, r->flap_cdeg);
    append_int(dst, &n, r->battery_mv);
    append_int(dst, &n, r->gps_valid);
    append_int(dst, &n, r->failsafe);
    dst[n++] = '*';
    uint16_t crc = ff_tc_crc16(dst, n);
    for (unsigned int i = 0; i < 4; ++i) {
        dst[n++] = (uint8_t)hex[(crc >> (12u - i * 4u)) & 15u];
    }
    dst[n++] = '\r';
    dst[n++] = '\n';
    return n;
}
