precision mediump float;
attribute vec4 pos;
attribute vec4 v;
varying vec4 w;
uniform vec4 u;
vec2 r(vec2 t, float a) {
    float c = cos(a);
    float s = sin(a);
    return t * mat2(c, s, -s, c);
}
void main() {
    w = vec4((r(v.xy, u.x) + r(v.zw, 0.5)), 0.0, 1.0);
    gl_Position = pos;
}
