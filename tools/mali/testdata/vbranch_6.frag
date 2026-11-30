#version 100
/* vbranch_1 whose side swaps the pair's lanes (`<`). */
precision mediump float;
varying vec2 v_uv;
void main() {
    vec2 c = v_uv;
    if (v_uv.x < 0.5) {
        c = c.yx;
    }
    gl_FragColor = vec4(c, 0.0, 1.0);
}
