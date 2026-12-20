#ifndef FF_FEEDBACK_H
#define FF_FEEDBACK_H

#include "ff_tc.h"

#ifdef __cplusplus
extern "C" {
#endif

#define FF_REPORT_LEN 58u
#define FF_TEXT_CAPACITY 256u
#define FF_SIMPLE_CAPACITY 64u
#define FF_UNKNOWN_INDEX UINT16_MAX

enum ff_decision {
    FF_WAIT = 0, FF_FOLLOW = 1, FF_ACCELERATE = 2, FF_SLOW = 3, FF_AVOID = 4,
    FF_TAKEOFF = 5, FF_GLIDE = 6, FF_LAND = 7, FF_DETOUR = 8, FF_STOP = 9, FF_PROTECT = 10
};

enum ff_reason {
    FF_REASON_NORMAL = 0, FF_REASON_TURN = 1, FF_REASON_TERRAIN = 2,
    FF_REASON_READY_TO_LAUNCH = 3, FF_REASON_LOW_SPEED = 4, FF_REASON_TOUCHDOWN = 5,
    FF_REASON_LOST_POSITION = 6, FF_REASON_FINISH = 7, FF_REASON_HARDWARE = 8,
    FF_REASON_GLIDE_ZONE = 9
};

/* One snapshot of the actual firmware decision. Do not transmit this struct directly.
 * All coordinates share the editor's east/north origin. Positive yaw is CCW from east.
 * On the real vehicle set has_ref=false. In bench mode echo the input actually used.
 */
typedef struct {
    uint16_t seq;
    uint32_t time_ms;
    bool has_ref;
    uint16_t echo_seq;
    uint32_t echo_ms;
    uint16_t index;                 /* 0-based, FF_UNKNOWN_INDEX if unknown */
    uint8_t kind, phase, decision;
    uint16_t reason;
    bool position_valid;
    int32_t x_mm, y_mm, z_mm, speed_mm_s;
    int16_t yaw_cdeg, pitch_cdeg, roll_cdeg, steer_cdeg;
    int16_t throttle_pm;            /* -1000..1000 */
    uint16_t brake_pm;              /* 0..1000 */
    int16_t flap_cdeg;
    uint16_t battery_mv;            /* 0 if not measured */
    bool gps_valid, failsafe;
} ff_report_t;

/* Return the byte count, or 0 on invalid input/insufficient space.
 * Text encoders include CR LF in the count, no terminating NUL.
 * All functions are allocation-free and use integer arithmetic only.
 */
size_t ff_feedback_binary(const ff_report_t *r, uint8_t *dst, size_t capacity);
size_t ff_feedback_text(const ff_report_t *r, uint8_t *dst, size_t capacity);
/* templates/feedback-minimal.txt, without a checksum or input reference. */
size_t ff_feedback_minimal(const ff_report_t *r, uint8_t *dst, size_t capacity);

#ifdef __cplusplus
}
#endif
#endif
