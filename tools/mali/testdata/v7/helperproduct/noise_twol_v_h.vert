precision highp float;
attribute vec4 pos;
attribute vec4 v;
varying vec4 w;
uniform vec4 u;
float h(vec2 t) { return fract(sin(dot(t, vec2(12.9, 78.2))) * 43.5); }
vec2 r(vec2 t) { return vec2(h(mat2(0.8, 0.6, -0.6, 0.8) * t)); }
void main() {
    vec2 x = r(v.xy);
    vec2 y = r(v.zw);
    w = vec4((x * y), 0.0, 1.0);
    gl_Position = pos;
}
