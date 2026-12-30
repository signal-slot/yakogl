precision mediump float;
attribute vec4 pos;
attribute vec4 v;
varying vec4 w;
uniform vec4 u;
uniform mat2 m2;
vec2 r(mat2 m, vec2 t) { return m * t; }
void main() {
    w = vec4(r(m2, v.xy * 3.0 - 1.0), 0.0, 1.0);
    gl_Position = pos;
}
