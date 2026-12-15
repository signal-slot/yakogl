#version 100
/* gm2_ideaslane_4: one lamp of gm2_ideaslane_3 with a specular term too: the
 * mirrored lamp direction against the view direction raised to a constant
 * power, added to the diffuse colour. */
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
    vec3 r = reflect(-l, n);
    float s = pow(max(0.0, dot(r, v_dir)), 12.0);
    float d = max(0.0, dot(n, l));
    gl_FragColor = vec4(d * vec3(0.9, 0.3, 0.1) + s * vec3(0.4), 1.0);
}
