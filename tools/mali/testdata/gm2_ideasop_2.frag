#version 100
/* study-op-ideas: the same `&&` choice made by a vec4 function of two vec4s
 * with two returns, its result the colour. */
precision mediump float;
uniform vec4 u_q;
varying vec4 v_p;
vec4 pick(vec4 m, vec4 n) {
    if (m.w == 0.0 && n.w == 0.0)
        return n - m;
    return m;
}
void main() {
    gl_FragColor = pick(v_p, u_q);
}
