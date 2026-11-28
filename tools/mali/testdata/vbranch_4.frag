#version 100
/* vbranch_1 against a uniform's component instead of a constant. */
precision mediump float;
uniform vec4 u_c;
varying vec2 v_uv;
void main() {
    vec2 c = v_uv;
    if (v_uv.x > u_c.x) {
        c = c * 0.5;
    }
    gl_FragColor = vec4(c, 0.0, 1.0);
}
