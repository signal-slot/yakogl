#version 100
/* fold-fs-rsq16 (fold-audit-fs item 6): gm2_texmulti_5's tilt-shift step
 * with factors that are not halves' powers of two. `k * s` of the step
 * `s = 0.1 * abs(..) / 0.5` meets in NIR after lower_precision: the
 * constants are halves and their product is rounded once (tilt_steps). */
precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_s0;
const float StepY = 0.1;
const float Tilt = 0.5;
void main() {
    vec2 tc = v_uv;
    float s = StepY * abs(Tilt - tc.y) / abs(1.0 - Tilt);
    vec4 r =
        texture2D(u_s0, tc + vec2(0.0, -3.0 * s)) * 0.1875 +
        texture2D(u_s0, tc + vec2(0.0, -1.5 * s)) * 0.203125 +
        texture2D(u_s0, tc + vec2(0.0, 0.0 * s)) * 0.21875 +
        texture2D(u_s0, tc + vec2(0.0, 1.5 * s)) * 0.203125 +
        texture2D(u_s0, tc + vec2(0.0, 3.0 * s)) * 0.1875 +
        0.0;
    gl_FragColor = vec4(r.xyz, 1.0);
}
