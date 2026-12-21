/* Verify the round-trip and competition replays with the same code that runs on TC. */
#include "../firmware/tc/ff_tc.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv)
{
    ff_tc_rx_t rx = {0};
    ff_tc_sample_t s = {0};
    unsigned frames = 0, landings = 0, failures = 0;
    unsigned last_phase = FF_PHASE_READY;
    uint32_t last_time = 0;
    int c;
    assert(argc == 4);
    FILE *input = fopen(argv[1], "rb");
    assert(input != NULL);
    while ((c = fgetc(input)) != EOF) {
        if (ff_tc_push(&rx, (uint8_t)c, &s)) {
            assert(s.seq == frames);
            if (frames == 0) {
                assert(s.phase == FF_PHASE_READY && s.time_ms == 0);
            } else {
                uint32_t dt = s.time_ms - last_time;
                assert(dt == 20 || (s.phase == FF_PHASE_FINISHED && dt == 10));
            }
            if (last_phase != s.phase) {
                landings += s.phase == FF_PHASE_LANDING;
                failures += s.phase == FF_PHASE_FAILED;
            }
            last_time = s.time_ms;
            last_phase = s.phase;
            ++frames;
        }
    }
    assert(!ferror(input));
    assert(ftell(input) == (long)(frames * FF_TC_FRAME_LEN));
    fclose(input);
    assert(rx.rejected == 0 && rx.used == 0);
    assert(s.phase == FF_PHASE_FINISHED && s.speed_mm_s == 0);
    assert(s.kind == FF_KIND_FINISH && s.index == strtoul(argv[3], NULL, 10) && s.gps_valid);
    assert(landings == (argv[2][0] == '2' ? 2u : 0u));
    assert(failures == 2 - landings);
    printf("%u frames, %u successful landings, %u failures\n", frames, landings, failures);
    return 0;
}
