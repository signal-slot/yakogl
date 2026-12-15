#version 100
/* gm2_ideaslane_6: the select chain of gm2_ideaslane_2 dotted with a
 * varying, so each lane of the chain is read alone (no pair of lanes), and
 * the dot scales a constant colour. */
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
    vec3 l = lampdir(v_eye, u_lp);
    gl_FragColor = vec4(dot(l, v_nrm) * vec3(0.9, 0.3, 0.1), 1.0);
}
