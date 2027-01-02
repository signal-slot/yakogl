#version 300 es
precision highp float;
precision highp int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
float A; float B; struct S { float a; float b; }; S s;
float h() { A = k; B = k + 1.0; s.a = k + 3.0; return d.z; }
float use(float a, S b, float c, float y) { return a * b.a + b.b + c * y; }
void main() {
    float r = 0.0;
    A = d.x; B = d.y; s.a = d.w; s.b = d.x; r = use(A, s, B, h());
    o = vec4(r);
}
