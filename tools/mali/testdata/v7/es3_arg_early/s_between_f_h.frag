#version 300 es
precision highp float;
precision highp int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
float A; float B; struct S { float a; float b; }; S s;
float h() { A = k; B = k + 1.0; s.a = k + 3.0; return d.z; }
void main() {
    float r = 0.0;
    A = d.x; B = d.y; s.a = d.w; s.b = d.x; float t = A; S t2 = s; float t3 = B; float y = h(); r = t * t2.a + t2.b + t3 * y;
    o = vec4(r);
}
