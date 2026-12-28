precision mediump float;
varying vec4 v;
uniform mat3 k;
uniform vec3 a;
void main() {
    mat3 m = mat3(k * v.xyz, k * a, a);
    gl_FragColor = vec4(m * v.xyz, v.w);
}
