/* Host-side C99 check. Include ff_camera_frame.h in one translation unit only.
 * Use the same pixel indexing in your TC image-processing test harness. */
#include <stdint.h>
#include <stdio.h>
#include "ff_camera_frame.h"

static uint8_t intensity(unsigned y, unsigned x)
{
#if FF_CAMERA_CHANNELS == 1
    return ff_camera_pixels[y][x];
#else
    const uint8_t *p = &ff_camera_pixels[y][3u * x];
    return (uint8_t)((77u * p[0] + 150u * p[1] + 29u * p[2] + 128u) >> 8);
#endif
}

int main(int argc, char **argv)
{
    unsigned x, y, k;
    unsigned bright = 0;
    FILE *raw = NULL;
    if (argc > 1) {
        raw = fopen(argv[1], "rb");
        if (!raw) return 2;
    }
    for (y = 0; y < FF_CAMERA_HEIGHT; ++y) {
        for (x = 0; x < FF_CAMERA_WIDTH; ++x) {
            if (intensity(y, x) >= 128u) ++bright;
        }
        if (raw) {
            for (k = 0; k < FF_CAMERA_STRIDE; ++k) {
                if (fgetc(raw) != (int)ff_camera_pixels[y][k]) {
                    fprintf(stderr, "Mismatch at row %u byte %u\n", y, k);
                    fclose(raw);
                    return 3;
                }
            }
        }
    }
    if (raw) {
        int end = fgetc(raw);
        int failed = ferror(raw);
        if (fclose(raw) != 0 || end != EOF || failed) return 4;
    }
    printf("%u x %u x %u, %lu bytes, %u bright pixels\n",
           FF_CAMERA_WIDTH, FF_CAMERA_HEIGHT, FF_CAMERA_CHANNELS,
           (unsigned long)sizeof(ff_camera_pixels), bright);
    return 0;
}
