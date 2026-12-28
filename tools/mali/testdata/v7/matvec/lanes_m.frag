precision mediump float;
varying vec4 v;
uniform mat2 k;
uniform mat3 n;
void main() {
    gl_FragColor = vec4(k * v.zw, k * v.wx) + vec4(n * v.wzx, 0.0);
}
