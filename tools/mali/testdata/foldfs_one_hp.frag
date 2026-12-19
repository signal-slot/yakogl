#version 100
/* fold-fs-tiltone, control of foldfs_one_mp: the highp step `1.0001 * s`
 * of the same coordinate, written as the colour (a highp texture result
 * is a different defect). The factor is an fp32 constant, not 1.0: Mesa
 * keeps the multiply (FAU 0x3f800347), and tilt_steps (fp16 nodes only)
 * does not touch it. */
precision highp float;
varying vec2 v_uv;
const float Tilt = 0.5;
void main() {
    vec2 tc = v_uv;
    float s = abs(Tilt - tc.y);
    gl_FragColor = vec4(tc + vec2(0.0, 1.0001 * s), 0.0, 1.0);
}
