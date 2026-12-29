attribute vec3 a_pos;
attribute vec3 a_normal;
uniform mat4 u_viewProj;
uniform mat4 u_model;
uniform vec3 u_eye;
uniform float u_eta;
varying vec3 v_reflect;
varying vec3 v_refract;
varying float v_fresnel;
void main() {
    vec4 w = u_model * vec4(a_pos, 1.0);
    vec3 n = normalize((u_model * vec4(a_normal, 0.0)).xyz);
    vec3 i = normalize(w.xyz - u_eye);
    v_reflect = reflect(i, n);
    v_refract = refract(i, n, u_eta);
    float r0 = (1.0 - u_eta) / (1.0 + u_eta);
    r0 *= r0;
    v_fresnel = r0 + (1.0 - r0) * pow(1.0 + min(dot(i, n), 0.0), 5.0);
    gl_Position = u_viewProj * w;
}
