precision mediump float;
attribute vec4 pos;
attribute vec4 v;
varying vec4 w;
uniform vec4 u;
uniform mat3 m3;
vec3 r(vec3 t) { return normalize(m3 * t); }
void main() {
    w = vec4(r(r(v.xyz)), 1.0);
    gl_Position = pos;
}
