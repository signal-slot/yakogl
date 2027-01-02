#version 300 es
precision mediump float;
precision mediump int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { vec3 p; float q; };
S s;
void main() {
    float r = 0.0;
    s.p = d.xyz; s.q = k;
    float t = s.p.x = s.p.y = k; r = t;
    o = vec4(r, vec3(s.p.x, s.p.y, s.p.z));
}
