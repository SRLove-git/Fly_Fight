/* Host-only firmware stub for testing both directions without a UART.
 * The decision codes below are synthetic test inputs, not a vehicle controller. */
#include "../firmware/tc/ff_feedback.h"

#include <stdio.h>
#include <string.h>

static ff_report_t simulated_board(const ff_tc_sample_t *s, bool field)
{
    bool loss = field && s->time_ms >= 13900u && s->time_ms < 14800u;
    ff_report_t r = {
        .seq = s->seq, .time_ms = s->time_ms + 3200u,
        .has_ref = !field, .echo_seq = s->seq, .echo_ms = s->time_ms,
        .index = s->index, .kind = s->kind, .phase = s->phase,
        .position_valid = !loss,
        .x_mm = s->x_mm + (field ? 180 : 0), .y_mm = s->y_mm,
        .z_mm = s->z_mm, .speed_mm_s = s->speed_mm_s,
        .yaw_cdeg = s->yaw_cdeg, .pitch_cdeg = s->pitch_cdeg, .roll_cdeg = s->roll_cdeg,
        .steer_cdeg = (int16_t)(s->yaw_rate_cdeg_s / 6),
        .throttle_pm = 420, .brake_pm = 0, .flap_cdeg = 0,
        .battery_mv = (uint16_t)(12350u - (s->time_ms / 40u) % 1500u),
        .gps_valid = !loss && s->gps_valid, .failsafe = loss
    };
    if (s->phase == FF_PHASE_FINISHED) {
        r.decision = FF_STOP; r.reason = FF_REASON_FINISH; r.throttle_pm = 0; r.brake_pm = 900;
    } else if (s->phase == FF_PHASE_READY) {
        r.decision = FF_WAIT; r.throttle_pm = 0;
    } else if (loss) {
        r.decision = FF_PROTECT; r.reason = FF_REASON_LOST_POSITION; r.throttle_pm = 0; r.brake_pm = 500;
    } else if (s->phase == FF_PHASE_TAKEOFF) {
        r.decision = FF_TAKEOFF; r.reason = FF_REASON_READY_TO_LAUNCH; r.flap_cdeg = 1200;
    } else if (s->phase == FF_PHASE_GLIDE) {
        r.decision = FF_GLIDE; r.reason = FF_REASON_GLIDE_ZONE; r.throttle_pm = 0; r.flap_cdeg = 450;
    } else if (s->phase == FF_PHASE_LANDING) {
        r.decision = FF_LAND; r.reason = FF_REASON_TOUCHDOWN; r.throttle_pm = 200; r.flap_cdeg = -100;
    } else if (s->phase == FF_PHASE_FAILED || s->kind == FF_KIND_DETOUR) {
        r.decision = FF_DETOUR; r.reason = FF_REASON_LOW_SPEED;
    } else if (s->kind == FF_KIND_CONE) {
        r.decision = FF_AVOID; r.reason = FF_REASON_TURN;
    } else if (s->kind == FF_KIND_GRASS || s->kind == FF_KIND_BUMPS || s->kind == FF_KIND_RAMP) {
        r.decision = FF_SLOW; r.reason = FF_REASON_TERRAIN; r.throttle_pm = 180; r.brake_pm = 100;
    } else if (s->accel_mm_s2 > 0) {
        r.decision = FF_ACCELERATE; r.throttle_pm = 740;
    } else {
        r.decision = FF_FOLLOW;
    }
    return r;
}

int main(int argc, char **argv)
{
    if (argc != 5 || (strcmp(argv[4], "bench") && strcmp(argv[4], "field"))) {
        fputs("Usage: board_reply input.bin new-reply.bin new-reply.txt bench|field\n", stderr);
        return 2;
    }
    FILE *input = fopen(argv[1], "rb");
    if (!input) {
        return 1;
    }
    FILE *bin = fopen(argv[2], "wbx");
    FILE *text = fopen(argv[3], "wbx");
    if (!bin || !text) {
        fputs("Use new output paths\n", stderr);
        return 1;
    }
    ff_tc_rx_t parser = {0};
    ff_tc_sample_t s;
    int c;
    unsigned frames = 0;
    while ((c = fgetc(input)) != EOF) {
        if (ff_tc_push(&parser, (uint8_t)c, &s)) {
            uint8_t bytes[FF_TEXT_CAPACITY];
            ff_report_t r = simulated_board(&s, strcmp(argv[4], "field") == 0);
            size_t n = ff_feedback_binary(&r, bytes, sizeof bytes);
            if (!n || fwrite(bytes, 1, n, bin) != n) {
                return 1;
            }
            n = ff_feedback_text(&r, bytes, sizeof bytes);
            if (!n || fwrite(bytes, 1, n, text) != n) {
                return 1;
            }
            ++frames;
        }
    }
    if (ferror(input) || fclose(input) || fclose(bin) || fclose(text) ||
        parser.used || parser.rejected || !frames) {
        return 1;
    }
    printf("Synthetic board: %u replies in each format\n", frames);
    return 0;
}
