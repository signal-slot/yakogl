#version 100
/* gm2_ideaslane_1: one early return in a function of a varying point and a
 * uniform point; the function's vec3 result is the colour's rgb. Mesa
 * flattens the if into a select of the two returns. */
precision mediump float;
varying vec4 v_eye;
varying vec3 v_nrm;
varying vec3 v_dir;
uniform vec4 u_lp;
vec3 lampdir(vec4 p, vec4 q) {
    if (p.w == 0.0)
        return vec3(-p);
    return q.xyz / q.w - p.xyz / p.w;
}
void main() {
    gl_FragColor = vec4(lampdir(v_eye, u_lp), 1.0);
}
