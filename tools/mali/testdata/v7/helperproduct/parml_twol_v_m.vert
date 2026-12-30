precision mediump float;
attribute vec4 pos;
attribute vec4 v;
varying vec4 w;
uniform vec4 u;
vec2 r(vec2 t, mat2 m) { return m * t; }
void main() {
    vec2 x = r(v.xy, mat2(0.8, 0.6, -0.6, 0.8));
    vec2 y = r(v.zw, mat2(0.8, 0.6, -0.6, 0.8));
    w = vec4((x * y), 0.0, 1.0);
    gl_Position = pos;
}
