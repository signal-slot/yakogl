#version 100
/* study-op-ideas: a vec4 function of two vec4s with three returns, the
 * `&&` of both w compares first, then the first operand's w compare alone;
 * the last return the second operand. */
precision mediump float;
uniform vec4 u_q;
varying vec4 v_p;
vec4 pick(vec4 m, vec4 n) {
    if (m.w == 0.0 && n.w == 0.0)
        return n - m;
    if (m.w == 0.0)
        return -m;
    return n;
}
void main() {
    gl_FragColor = pick(v_p, u_q);
}
