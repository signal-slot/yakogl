precision mediump float;
attribute vec4 pos;
attribute vec4 v;
varying vec4 w;
uniform vec4 u;
vec3 r(vec3 t) { return mat3(0.299, 0.596, 0.211, 0.587, -0.274, -0.523, 0.114, -0.322, 0.312) * t; }
void main() {
    w = vec4((r(v.xyz) + r(v.wzy)), 1.0);
    gl_Position = pos;
}
