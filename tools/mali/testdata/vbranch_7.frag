#version 100
/* Not lowered: the compare also selects a pair of constants (Mesa: one MUX.v2i16 of two pushed constant pairs). */
precision mediump float;
varying vec2 v_uv;
void main() {
    vec4 c = vec4(v_uv, 0.5, 1.0);
    if (v_uv.x > 0.5) {
        c = c * 0.5;
    }
    gl_FragColor = c;
}
