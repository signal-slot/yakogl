#version 100
/* #32 plan #367 proto-terrain-fs: terrain's tilt-shift, 9 horizontal taps at tilt 0.5 (terrain fs bbba's shape),
 * with glmark2's centre tap `0.0 * st` and trailing `+ 0.0` (original reduction)
 * (tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; family TEX_MULTI, tilt form). */
precision mediump float;
const float Step = 0.00125;
const float Tilt = 0.5;
uniform sampler2D u_s0;
varying vec2 v_uv;
void main() {
    vec4 acc;
    vec2 uv = v_uv;
    float st = Step * abs(Tilt - uv.y) / abs(1.0 - Tilt);
    acc =
        texture2D(u_s0, uv + vec2(-4.0 * st, 0.0)) * 0.050000 +
        texture2D(u_s0, uv + vec2(-3.0 * st, 0.0)) * 0.060000 +
        texture2D(u_s0, uv + vec2(-2.0 * st, 0.0)) * 0.070000 +
        texture2D(u_s0, uv + vec2(-1.0 * st, 0.0)) * 0.080000 +
        texture2D(u_s0, uv + vec2(0.0 * st, 0.0)) * 0.090000 +
        texture2D(u_s0, uv + vec2(1.0 * st, 0.0)) * 0.080000 +
        texture2D(u_s0, uv + vec2(2.0 * st, 0.0)) * 0.070000 +
        texture2D(u_s0, uv + vec2(3.0 * st, 0.0)) * 0.060000 +
        texture2D(u_s0, uv + vec2(4.0 * st, 0.0)) * 0.050000 +
        0.0;
    gl_FragColor = vec4(acc.xyz, 1.0);
}
