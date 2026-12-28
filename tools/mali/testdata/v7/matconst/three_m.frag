precision mediump float;
varying vec4 v;
void main() {
    mat3 m = mat3(0.4, 0.3, 0.2, 0.1, 0.7, 0.2, 0.1, 0.1, 0.9);
    gl_FragColor = vec4(m * v.xyz, v.w) + vec4(m[1], 0.0);
}
