precision highp float;
attribute vec4 pos;
attribute vec4 v;
varying vec4 w;
uniform vec4 u;
uniform mat2 m2;
vec2 r(vec2 t) { return t * m2; }
void main() {
    vec2 p = v.xy * 2.0;
    vec2 z = r(p);
    w = vec4(z, 0.0, 1.0);
    gl_Position = pos;
}
