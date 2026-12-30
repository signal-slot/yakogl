precision mediump float;
attribute vec4 pos;
attribute vec2 a;
attribute vec3 k;
varying vec4 w0;
void main() {
    vec3 w = a.xyx;
    w0 = vec4(mat3(k, k.yzx, k.zxy) * w, 1.0);
    gl_Position = pos;
}
