#version 100
/* study-op-ideas: gm2_ideasop_8's chain with the `&&` test last, so its
 * select is the innermost and reads the two single-compare selects' local
 * only through its else side. */
precision mediump float;
uniform vec4 u_q;
varying vec4 v_p;
void main() {
    vec4 r = u_q - v_p;
    if (v_p.w == 0.0)
        r = -v_p;
    if (u_q.w == 0.0)
        r = u_q;
    if (v_p.w == 0.0 && u_q.w == 0.0)
        r = v_p + u_q;
    gl_FragColor = r;
}
