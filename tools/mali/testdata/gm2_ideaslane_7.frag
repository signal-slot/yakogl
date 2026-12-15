#version 100
/* gm2_ideaslane_7: three lamps in a local array set from three uniforms and
 * a loop with a constant bound summing a clamped diffuse term of each
 * normalised select chain: gm2_ideaslane_5 without the specular term. */
precision mediump float;
varying vec4 v_eye;
varying vec3 v_nrm;
varying vec3 v_dir;
uniform vec4 u_lpa;
uniform vec4 u_lpb;
uniform vec4 u_lpc;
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
    vec4 lamp[3];
    lamp[0] = u_lpa;
    lamp[1] = u_lpb;
    lamp[2] = u_lpc;
    vec3 n = normalize(v_nrm);
    vec3 dsum = vec3(0.0);
    for (int i = 0; i < 3; i++)
        dsum += max(0.0, dot(n, normalize(lampdir(v_eye, lamp[i])))) * vec3(0.9, 0.3, 0.1);
    gl_FragColor = vec4(dsum, 1.0);
}
