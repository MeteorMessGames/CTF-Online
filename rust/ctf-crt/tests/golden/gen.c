/* Generates the golden outputs from the original C filter (jones engine, MIT).
 * gcc -O2 -I$J gen.c $J/crt_filter.c -lm -o gen   with J=<path to crt_filter.c>
 * ./gen <style 0=crt 1=sharp> <look 0|1> <par> <integer 0|1> <scale> <dw> <dh> <out.bin>   (source: 64x48 synthetic picture) */
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <stdbool.h>
#include "crt_filter.h"
static uint32_t pix(int x, int y) {
    int r = (x * 37 + y * 11) & 255, g = (x * 5 + y * 53) & 255, b = ((x ^ y) * 9) & 255;
    if (((x / 8) + (y / 8)) & 1) { int t = r; r = b; b = g; g = t; }
    if (x < 3 || y < 2) r = g = b = 255;           /* bright border */
    if (x > 40 && x < 50 && y > 20 && y < 30) r = g = b = 0;  /* dark block */
    return 0xFF000000u | (uint32_t)r << 16 | (uint32_t)g << 8 | (uint32_t)b;
}
int main(int argc, char **argv) {
    int style = atoi(argv[1]), look = atoi(argv[2]); float par = (float)atof(argv[3]);
    int integer = atoi(argv[4]), scale = atoi(argv[5]), dw = atoi(argv[6]), dh = atoi(argv[7]);
    int sw = 64, sh = 48;
    uint32_t *src = malloc(sw * sh * 4), *dst = calloc((size_t)dw * dh, 4);
    for (int y = 0; y < sh; y++) for (int x = 0; x < sw; x++) src[y * sw + x] = pix(x, y);
    crt_set_style(style ? CRT_STYLE_SHARP : CRT_STYLE_CRT); crt_set_look(look);
    crt_set_aspect(par); crt_set_integer(integer); crt_set_scale(scale);
    crt_render(dst, dw, dh, src, sw, sh, false);
    FILE *f = fopen(argv[8], "wb"); fwrite(dst, 4, (size_t)dw * dh, f); fclose(f); return 0;
}
