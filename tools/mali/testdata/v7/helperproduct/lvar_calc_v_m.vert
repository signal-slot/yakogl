precision mediump float;
attribute vec4 pos;
attribute vec4 v;
varying vec4 w;
uniform vec4 u;
vec2 r(vec2 t) {
    mat2 m = mat2(0.8, 0.6, -0.6, 0.8);
    return m * t;
}
void main() {
    w = vec4(r(v.xy * 3.0 - 1.0), 0.0, 1.0);
    gl_Position = pos;
}
