#version 100
/* study-op-ideas: a clamped dot product of a varying vector and a uniform
 * one raised to a constant power, a mediump specular term, the colour's
 * grey. */
precision mediump float;
uniform vec4 u_q;
varying vec4 v_p;
void main() {
    float k = pow(max(0.0, dot(v_p.xyz, u_q.xyz)), 24.0);
    gl_FragColor = vec4(k, k, k, 1.0);
}
