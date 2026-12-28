precision mediump float;
varying vec4 v;
uniform mat3 a;
uniform vec3 s;
void main() {
    mat3 m = mat3(v.xyz, s, v.wzy);
    vec3 r = m * (a * v.xyz);
    gl_FragColor = vec4(r + a * (m * s), 1.0);
}
