#version 100
/* study-op-ideas: a mediump vec4 local chosen by a chain of three `if`s,
 * the first on the `&&` of a varying's and a uniform's w compares, the
 * next two on each compare alone, so both compares have another reader
 * and the 16-bit iand stays; every side fp16. */
precision mediump float;
uniform vec4 u_q;
varying vec4 v_p;
void main() {
    vec4 r = u_q - v_p;
    if (v_p.w == 0.0 && u_q.w == 0.0)
        r = v_p + u_q;
    else if (v_p.w == 0.0)
        r = -v_p;
    else if (u_q.w == 0.0)
        r = u_q;
    gl_FragColor = r;
}
