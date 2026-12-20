#include "../firmware/tc/ff_feedback.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

int main(void)
{
    ff_report_t r = {
        .seq = UINT16_MAX, .time_ms = UINT32_MAX, .has_ref = true,
        .echo_seq = 4660, .echo_ms = 123456, .index = 6,
        .kind = FF_KIND_GLIDE, .phase = FF_PHASE_GLIDE, .decision = FF_GLIDE, .reason = 9,
        .position_valid = true, .x_mm = -1250, .y_mm = 3750,
        .z_mm = 125, .speed_mm_s = 12500, .yaw_cdeg = -10025,
        .pitch_cdeg = 350, .roll_cdeg = -125, .steer_cdeg = -550,
        .throttle_pm = -210, .brake_pm = 42, .flap_cdeg = 840,
        .battery_mv = 12100, .gps_valid = true, .failsafe = false
    };
    uint8_t buf[FF_TEXT_CAPACITY + 1];
    memset(buf, 0xaa, sizeof buf);
    assert(!ff_feedback_binary(&r, buf, FF_REPORT_LEN-1));
    assert(!ff_feedback_text(&r, buf, FF_TEXT_CAPACITY-1));
    assert(!ff_feedback_text(NULL, buf, sizeof buf));
    assert(!ff_feedback_binary(&r, NULL, sizeof buf));
    assert(buf[0] == 0xaa);
    assert(ff_feedback_binary(&r, buf, FF_REPORT_LEN) == FF_REPORT_LEN);
    assert(buf[FF_REPORT_LEN] == 0xaa);
    for (size_t i = 0; i < FF_REPORT_LEN; ++i) {
        printf("%02X%c", (unsigned int)buf[i], i+1 == FF_REPORT_LEN ? '\n' : ' ');
    }
    size_t n = ff_feedback_text(&r, buf, sizeof buf);
    assert(n && n < FF_TEXT_CAPACITY && buf[n] == 0xaa);
    fwrite(buf, 1, n, stdout);
    r.x_mm = INT32_MIN; r.y_mm = INT32_MAX; r.z_mm = INT32_MIN;
    r.echo_ms = UINT32_MAX; r.index = FF_UNKNOWN_INDEX;
    n = ff_feedback_text(&r, buf, sizeof buf);
    assert(n && n < FF_TEXT_CAPACITY && buf[n] == 0xaa);
    buf[n] = 0;
    assert(strstr((const char *)buf, "-2147483648,2147483647,-2147483648"));
    r.has_ref = false;
    r.position_valid = false;
    assert(ff_feedback_binary(&r, buf, FF_REPORT_LEN));
    assert(buf[21] == 4 && buf[6] == 0 && buf[7] == 0 && buf[12] == 0 && buf[15] == 0);
    assert(buf[24] == 0 && buf[27] == 0 && buf[28] == 0 && buf[31] == 0);
    r.throttle_pm = 1001;
    assert(!ff_feedback_binary(&r, buf, sizeof buf));
    assert(!ff_feedback_text(&r, buf, sizeof buf));
    r.throttle_pm = -1001;
    assert(!ff_feedback_binary(&r, buf, sizeof buf));
    r.throttle_pm = 0; r.steer_cdeg = 18001;
    assert(!ff_feedback_binary(&r, buf, sizeof buf));
    r.steer_cdeg = 0; r.index = 512;
    assert(!ff_feedback_binary(&r, buf, sizeof buf));
    r = (ff_report_t) {
        .seq = 12, .time_ms = 240, .index = 4, .kind = FF_KIND_GLIDE,
        .phase = FF_PHASE_TAKEOFF, .decision = FF_TAKEOFF, .speed_mm_s = 10200,
        .steer_cdeg = -350, .throttle_pm = 750
    };
    const char simple[] = "$D,12,240,4,6,2,5,10.2,-3.5,75\r\n";
    memset(buf, 0xaa, sizeof buf);
    assert(!ff_feedback_minimal(&r, buf, FF_SIMPLE_CAPACITY - 1));
    n = ff_feedback_minimal(&r, buf, FF_SIMPLE_CAPACITY);
    assert(n == sizeof simple - 1 && buf[n] == 0xaa && !memcmp(buf, simple, n));
    r.speed_mm_s = -1; r.steer_cdeg = -1; r.throttle_pm = -1;
    n = ff_feedback_minimal(&r, buf, FF_SIMPLE_CAPACITY);
    buf[n] = 0;
    assert(strstr((const char *)buf, ",-0.001,-0.01,-0.1\r\n"));
    r.seq = UINT16_MAX; r.time_ms = UINT32_MAX; r.index = FF_UNKNOWN_INDEX;
    r.decision = UINT8_MAX; r.speed_mm_s = -199999; r.steer_cdeg = -17999;
    r.throttle_pm = -999;
    n = ff_feedback_minimal(&r, buf, FF_SIMPLE_CAPACITY);
    assert(n > 0 && n <= FF_SIMPLE_CAPACITY);
    puts("Board encoder tests passed");
    return 0;
}
