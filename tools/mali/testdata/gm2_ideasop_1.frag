#version 100
/* study-op-ideas: the `&&` of two w compares (a varying's and a uniform's)
 * choosing a mediump vec4 local between their difference and the varying,
 * with no function: the 16-bit iand of two fp16 masks read by the selects
 * of every colour lane. */
precision mediump float;
uniform vec4 u_q;
varying vec4 v_p;
void main() {
    vec4 r = v_p;
    if (v_p.w == 0.0 && u_q.w == 0.0)
        r = u_q - v_p;
    gl_FragColor = r;
}
