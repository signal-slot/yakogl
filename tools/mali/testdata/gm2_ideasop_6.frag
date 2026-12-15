#version 100
/* study-op-ideas: the four-return direction function of gm2_ideasop_4 with
 * its last return undivided (the difference of the points' xyz), so no
 * reciprocal of a run-time w; normalized as the colour. */
precision mediump float;
uniform vec4 u_q;
varying vec4 v_p;
vec3 dir(vec4 m, vec4 n) {
    if (m.w == 0.0 && n.w == 0.0)
        return vec3(n - m);
    if (m.w == 0.0)
        return vec3(-m);
    if (n.w == 0.0)
        return vec3(n);
    return n.xyz - m.xyz;
}
void main() {
    gl_FragColor = vec4(normalize(dir(v_p, u_q)), 1.0);
}
