#version 100
/* tiltone-unit: gm2_texmulti_5's tilt-shift step `s = 0.1 * abs(..) /
 * 0.09999`. After lower_precision Mesa reassociates the constants on the
 * halves (nir_opt_algebraic.py "Reassociate constants"): the half 0.1
 * (0x2e66) times the half of 1.0 / 0.09999 (10.0) is 0.999755859375,
 * which rounds once to the half 1.0 (0x3c00), and `fmul(a, 1.0)` is `a`
 * (tilt_steps' folded unit factor): the tap at `s` reads `abs(..)`
 * itself. In fp32 the product is 1.0001: the fold is on the halves only;
 * the taps at `k * s` reassociate past the unit factor either way. */
precision mediump float;
varying vec2 v_uv;
uniform sampler2D u_s0;
const float StepY = 0.1;
const float Tilt = 0.5;
void main() {
    vec2 tc = v_uv;
    float s = StepY * abs(Tilt - tc.y) / 0.09999;
    vec4 r =
        texture2D(u_s0, tc + vec2(0.0, -3.0 * s)) * 0.1875 +
        texture2D(u_s0, tc + vec2(0.0, -1.5 * s)) * 0.203125 +
        texture2D(u_s0, tc + vec2(0.0, 0.0 * s)) * 0.21875 +
        texture2D(u_s0, tc + vec2(0.0, s)) * 0.203125 +
        texture2D(u_s0, tc + vec2(0.0, 3.0 * s)) * 0.1875 +
        0.0;
    gl_FragColor = vec4(r.xyz, 1.0);
}
