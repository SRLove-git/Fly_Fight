/* Host-only test. Do not add this translation unit to the TC firmware. */
#include "ff_tc.h"

#include <assert.h>
#include <stdio.h>
#include <string.h>

static const uint8_t fixture[] = {
#include "sample_v1.inc"
};

static void expect_sample(ff_tc_rx_t *rx)
{
    ff_tc_sample_t sample = {0};
    for (size_t i = 0; i < sizeof fixture; ++i) {
        bool ready = ff_tc_push(rx, fixture[i], &sample);
        assert(ready == (i + 1 == sizeof fixture));
    }
    assert(sample.seq == 0x1234 && sample.index == 6);
    assert(sample.time_ms == 123456);
    assert(sample.x_mm == -1250 && sample.y_mm == 3750 && sample.z_mm == 125);
    assert(sample.distance_mm == 65750 && sample.speed_mm_s == 12500);
    assert(sample.yaw_rate_cdeg_s == 36025 && sample.accel_mm_s2 == -1375);
    assert(sample.yaw_cdeg == -10025 && sample.pitch_cdeg == 350 && sample.roll_cdeg == -125);
    assert(sample.kind == FF_KIND_GLIDE && sample.phase == FF_PHASE_GLIDE);
    assert(sample.gps_valid);
}

static void expect_no_sample(ff_tc_rx_t *rx, const uint8_t *bytes, size_t size)
{
    ff_tc_sample_t sample = {0};
    for (size_t i = 0; i < size; ++i) {
        bool ready = ff_tc_push(rx, bytes[i], &sample);
        assert(!ready && sample.seq == 0);
    }
}

int main(void)
{
    ff_tc_rx_t rx = {0};
    const uint8_t noise[] = {0, 0xa5, 0x5a, 0, 0xa5, 0xa5, 0x5a, 1};
    assert(sizeof fixture == FF_TC_FRAME_LEN);
    expect_no_sample(&rx, noise, sizeof noise);
    expect_sample(&rx);
    expect_sample(&rx);
    assert(rx.rejected == 0);

    for (size_t i = 0; i < sizeof fixture; ++i) {
        /* Truncation at every offset, then a valid frame. */
        expect_no_sample(&rx, fixture, i);
        expect_sample(&rx);

        /* Lose one byte in the middle of an otherwise complete frame. */
        expect_no_sample(&rx, fixture, i);
        expect_no_sample(&rx, fixture + i + 1, sizeof fixture - i - 1);
        expect_sample(&rx);

        /* Every possible single-bit flip must be detected. */
        for (unsigned int bit = 0; bit < 8u; ++bit) {
            uint8_t broken[sizeof fixture];
            memcpy(broken, fixture, sizeof fixture);
            broken[i] ^= (uint8_t)(1u << bit);
            expect_no_sample(&rx, broken, sizeof broken);
            expect_sample(&rx);
        }
    }
    assert(rx.rejected > 0);
    puts("Fly Fight TC v1 decoder tests passed");
    return 0;
}
