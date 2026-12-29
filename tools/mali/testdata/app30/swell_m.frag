precision mediump float;
varying vec3 v_pos;
varying vec3 v_normal;
uniform vec3 u_eye;
uniform vec3 u_deep;
uniform vec3 u_sky;
void main() {
    vec3 n = normalize(v_normal);
    vec3 e = normalize(u_eye - v_pos);
    float f = 0.02 + 0.98 * pow(1.0 - max(dot(n, e), 0.0), 5.0);
    gl_FragColor = vec4(mix(u_deep, u_sky, f), 1.0);
}
