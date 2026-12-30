precision mediump float;
attribute vec4 pos;
attribute vec2 a;
attribute vec3 k;
varying vec4 w0;
void main() {
    mat4 q = mat4(k, 1.0, k.yzx, 0.5, k.zxy, 0.25, k, 1.0);
    vec4 w = a.xyxy;
    w0 = q * w;
    gl_Position = pos;
}
