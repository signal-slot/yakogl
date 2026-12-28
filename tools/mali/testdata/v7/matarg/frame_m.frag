precision mediump float;
varying vec4 v;
uniform vec3 a;
void main() {
    vec3 n = normalize(v.xyz);
    vec3 t = normalize(a - n * dot(a, n));
    mat3 m = mat3(t, cross(n, t), n);
    gl_FragColor = vec4(m * a, v.w);
}
