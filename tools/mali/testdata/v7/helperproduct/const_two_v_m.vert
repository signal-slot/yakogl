precision mediump float;
attribute vec4 pos;
attribute vec4 v;
varying vec4 w;
uniform vec4 u;
const mat2 K = mat2(0.8, 0.6, -0.6, 0.8);
vec2 r(vec2 t) { return K * t; }
void main() {
    w = vec4((r(v.xy) + r(v.zw)), 0.0, 1.0);
    gl_Position = pos;
}
