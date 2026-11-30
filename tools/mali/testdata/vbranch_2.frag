#version 100
/* vbranch_1 with an else side: each side its own product, one select of the two. */
precision mediump float;
varying vec2 v_uv;
void main() {
    vec2 c;
    if (v_uv.x > 0.5) {
        c = v_uv * 0.5;
    } else {
        c = v_uv * 0.25;
    }
    gl_FragColor = vec4(c, 0.0, 1.0);
}
