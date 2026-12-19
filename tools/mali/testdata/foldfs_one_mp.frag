#version 100
/* fold-fs-tiltone: gm2_texmulti_5's tilt-shift step with a factor 1.0001
 * that rounds to the half 1.0 (0x3c00). After lower_precision Mesa's
 * `fmul(a, 1.0)` is `a` (nir_opt_algebraic.py), so the tap at `1.0001 * s`
 * reads `s` itself (tilt_steps' unit factor on the half). */
precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_s0;
const float Tilt = 0.5;
void main() {
    vec2 tc = v_uv;
    float s = abs(Tilt - tc.y);
    vec4 r =
        texture2D(u_s0, tc + vec2(0.0, -3.0 * s)) * 0.1875 +
        texture2D(u_s0, tc + vec2(0.0, -1.5 * s)) * 0.203125 +
        texture2D(u_s0, tc + vec2(0.0, 0.0 * s)) * 0.21875 +
        texture2D(u_s0, tc + vec2(0.0, 1.0001 * s)) * 0.203125 +
        texture2D(u_s0, tc + vec2(0.0, 3.0 * s)) * 0.1875 +
        0.0;
    gl_FragColor = vec4(r.xyz, 1.0);
}
