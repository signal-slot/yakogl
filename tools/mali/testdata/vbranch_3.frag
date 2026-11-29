#version 100
/* vbranch_1 on the second lane: the compare reads the converted pair's high half. */
precision mediump float;
varying vec2 v_uv;
void main() {
    vec2 c = v_uv;
    if (v_uv.y > 0.5) {
        c = c * 0.5;
    }
    gl_FragColor = vec4(c, 0.0, 1.0);
}
