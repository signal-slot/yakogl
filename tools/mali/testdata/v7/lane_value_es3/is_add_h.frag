#version 300 es
precision highp float;
precision highp int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { ivec3 p; int q; };
void main() {
    float r = 0.0;
    S s; s.p = ivec3(d.xyz); s.q = 2;
    int t = (s.p.y += int(k)); r = float(t);
    o = vec4(r, vec3(float(s.p.x), float(s.p.y), float(s.p.z)));
}
