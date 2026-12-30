precision mediump float;
varying vec2 a;
varying vec3 k;
void main() {
    vec3 w = a.xyx;
    gl_FragColor = vec4(mat3(k, k.yzx, k.zxy) * w, 1.0);
}
