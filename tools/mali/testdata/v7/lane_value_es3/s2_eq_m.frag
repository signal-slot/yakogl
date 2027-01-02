#version 300 es
precision mediump float;
precision mediump int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { vec2 p; float q; };
void main() {
    float r = 0.0;
    S s; s.p = d.xy; s.q = k;
    float t = (s.p.y = k); r = t;
    o = vec4(r, vec3(s.p.x, s.p.y, s.p.x));
}
