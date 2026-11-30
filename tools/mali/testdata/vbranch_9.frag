#version 100
/* Not lowered: the compared lane is converted alone (Mesa: FADD.f32 r1.h0, then the compare on r1.h00). */
precision mediump float;
varying vec2 v_uv;
varying vec2 v_w;
void main() {
    vec2 c = v_uv;
    if (v_w.x > 0.5) {
        c = c * 0.5;
    }
    gl_FragColor = vec4(c, 0.0, 1.0);
}
