#version 300 es
precision highp float;
precision highp int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct T { vec3 p; };
struct S { T t; float q; };
void main() {
    float r = 0.0;
    S s; s.t.p = d.xyz; s.q = k;
    float t = (s.t.p.y *= k); r = t;
    o = vec4(r, vec3(s.t.p.x, s.t.p.y, s.t.p.z));
}
