precision mediump float;
varying vec4 v;
uniform vec3 a;
mat3 frame(vec3 n) {
    vec3 t = normalize(cross(a, n));
    return mat3(t, cross(n, t), n);
}
void main() {
    mat3 m = frame(normalize(v.xyz));
    gl_FragColor = vec4(m * a, v.w);
}
