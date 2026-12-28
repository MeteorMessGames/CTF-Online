//! The same filters as GLSL 1.30, for the graphics card: a port of `crt_gpu.c` (MIT, (c) 2026 MeteorMessGames). Same constants
//! and math as the CPU version. Row 0 is the top; `flip` is the output height when drawing to a window (whose rows count from
//! the bottom), 0 when drawing to a texture.
//!
//! CRT takes two passes: GLOW (source size, linear light, blurred) and OUT. SHARP and PLAIN take one.

pub const VERTEX: &str = "#version 130
void main() {
    vec2 p = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
    gl_Position = vec4(p, 0.0, 1.0);
}
";

/// Goes in front of every fragment shader below.
pub const COMMON: &str = "#version 130
out vec4 frag;
uniform sampler2D src;
uniform ivec2 src_size;
uniform ivec2 origin;
uniform ivec2 content;
uniform int flip;
const float GAMMA = 2.2;
ivec2 here() { ivec2 p = ivec2(gl_FragCoord.xy); if (flip > 0) p.y = flip - 1 - p.y; return p; }
vec3 raw(ivec2 q) { return texelFetch(src, clamp(q, ivec2(0), src_size - 1), 0).rgb; }
vec3 srcpx(int x, int y) { return pow(raw(ivec2(x, y)), vec3(GAMMA)); }
";

pub const GLOW: &str = "void main() {
    ivec2 p = here();
    vec3 acc = vec3(0.0);
    for (int dy = -1; dy <= 1; dy++)
        for (int dx = -1; dx <= 1; dx++) acc += srcpx(p.x + dx, p.y + dy);
    frag = vec4(acc / 9.0, 1.0);
}
";

pub const OUT: &str = "uniform sampler2D glowt;
uniform float BMIN, BMAX, GAIN, GLOW;
const float SHARP = 2.5, MDIM = 0.70;
vec3 line_color(int j, float px) {
    float p = px - 0.5;
    float i = floor(p);
    float f = clamp((p - i - 0.5) * SHARP + 0.5, 0.0, 1.0);
    return mix(srcpx(int(i), j), srcpx(int(i) + 1, j), f);
}
vec3 glow_at(float px, float py) {
    vec2 q = vec2(px, py) - 0.5;
    vec2 b = floor(q), f = q - b;
    ivec2 i = ivec2(b), hi = src_size - 1;
    vec3 a = texelFetch(glowt, clamp(i, ivec2(0), hi), 0).rgb;
    vec3 c = texelFetch(glowt, clamp(i + ivec2(1, 0), ivec2(0), hi), 0).rgb;
    vec3 d = texelFetch(glowt, clamp(i + ivec2(0, 1), ivec2(0), hi), 0).rgb;
    vec3 e = texelFetch(glowt, clamp(i + ivec2(1, 1), ivec2(0), hi), 0).rgb;
    return mix(mix(a, c, f.x), mix(d, e, f.x), f.y);
}
vec3 beam(vec3 c, float d) {
    vec3 s = BMIN + (BMAX - BMIN) * c;
    return c * exp(-(d * d) / (2.0 * s * s));
}
void main() {
    ivec2 o = here();
    ivec2 p = o - origin;
    float px = (float(p.x) + 0.5) * float(src_size.x) / float(content.x);
    float sy = (float(p.y) + 0.5) * float(src_size.y) / float(content.y);
    float q = sy - 0.5;
    float j = floor(q), t = q - j;
    vec3 a = clamp(line_color(int(j), px), 0.0, 1.0);
    vec3 b = clamp(line_color(int(j) + 1, px), 0.0, 1.0);
    vec3 v = beam(a, t) + beam(b, 1.0 - t);
    int slot = o.x % 3;
    vec3 m = vec3(slot == 0 ? 1.0 : MDIM, slot == 1 ? 1.0 : MDIM, slot == 2 ? 1.0 : MDIM);
    v = v * m * GAIN + glow_at(px, sy) * GLOW;
    frag = vec4(pow(clamp(v, 0.0, 1.0), vec3(1.0 / GAMMA)), 1.0);
}
";

/// Whole source pixels, blended over one output pixel where two meet.
pub const SHARP: &str = "void main() {
    vec2 k = vec2(content) / vec2(src_size);
    vec2 q = (vec2(here() - origin) + 0.5) / k - 0.5;
    vec2 b = floor(q);
    vec2 f = clamp((q - b - 0.5) * k + 0.5, 0.0, 1.0);
    ivec2 i = ivec2(b);
    vec3 t = mix(raw(i), raw(i + ivec2(1, 0)), f.x);
    vec3 u = mix(raw(i + ivec2(0, 1)), raw(i + ivec2(1, 1)), f.x);
    frag = vec4(mix(t, u, f.y), 1.0);
}
";

pub const PLAIN: &str = "void main() { frag = vec4(raw((here() - origin) * src_size / content), 1.0); }
";

#[cfg(test)]
mod tests {
    #[test]
    fn constants_match_the_cpu_version() {
        assert!(super::COMMON.contains(&format!("GAMMA = {:.1};", crate::GAMMA)));
        assert!(super::OUT.contains(&format!("SHARP = {:.1}, MDIM = {:.2};", crate::SHARP, crate::MASK_DIM)));
    }
}
