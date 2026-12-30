precision highp float;
attribute vec4 pos;
attribute vec4 v;
varying vec4 w;
uniform vec4 u;
const mat2 K = mat2(0.8, 0.6, -0.6, 0.8);
vec2 r(vec2 t) { return K * t * 2.0; }
void main() {
    vec2 p = v.xy;
    float s = 0.0;
    for (int i = 0; i < 3; i++) {
        s += p.x * 0.5;
        p = r(p);
    }
    w = vec4(s);
    gl_Position = pos;
}
