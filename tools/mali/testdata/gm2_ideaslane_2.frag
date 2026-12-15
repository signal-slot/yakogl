#version 100
/* gm2_ideaslane_2: the four-way early-return function of a varying point
 * and a uniform point (both w zero, either w zero, neither), its vec3
 * result the colour's rgb: a chain of three selects. */
precision mediump float;
varying vec4 v_eye;
varying vec3 v_nrm;
varying vec3 v_dir;
uniform vec4 u_lp;
vec3 lampdir(vec4 p, vec4 q) {
    if (p.w == 0.0 && q.w == 0.0)
        return vec3(q - p);
    if (p.w == 0.0)
        return vec3(-p);
    if (q.w == 0.0)
        return vec3(q);
    return q.xyz / q.w - p.xyz / p.w;
}
void main() {
    gl_FragColor = vec4(lampdir(v_eye, u_lp), 1.0);
}
