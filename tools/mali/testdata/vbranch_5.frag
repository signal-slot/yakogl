#version 100
/* A branch on one lane of a vec4 varying: two pairs selected on one compare. */
precision mediump float;
varying vec4 v_c;
void main() {
    vec4 c = v_c;
    if (v_c.x > 0.5) {
        c = v_c * v_c;
    }
    gl_FragColor = c;
}
