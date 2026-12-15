#version 100
/* gm2_ideaslane_3: the select chain of gm2_ideaslane_2 normalised and dotted
 * with the normalised normal, a clamped diffuse factor scaling a constant
 * colour. */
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
    vec3 n = normalize(v_nrm);
    vec3 l = normalize(lampdir(v_eye, u_lp));
    float d = max(0.0, dot(n, l));
    gl_FragColor = vec4(d * vec3(0.9, 0.3, 0.1), 1.0);
}
