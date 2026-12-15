#version 100
/* study-op-ideas: the direction between two homogeneous points, a vec3
 * function of a varying and a uniform with four returns (both w zero, the
 * first w zero, the second w zero, else the difference of the divided
 * points), normalized as the colour. */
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
    return n.xyz / n.w - m.xyz / m.w;
}
void main() {
    gl_FragColor = vec4(normalize(dir(v_p, u_q)), 1.0);
}
