#version 300 es
precision highp float;
precision highp int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { vec3 p[2]; };
float use(float a, float b) { return a * b; }
void main() {
    float r = 0.0;
    S s; s.p[0] = d.xyz; s.p[1] = d.yzw;
    r = use(s.p[1].x += k, d.w);
    o = vec4(r, vec3(s.p[1].x, s.p[1].y, s.p[1].z));
}
