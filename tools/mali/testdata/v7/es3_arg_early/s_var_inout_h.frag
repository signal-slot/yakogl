#version 300 es
precision highp float;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { float a; float b; };
S G;
float k2;
int n;
void main() {
    float r = 0.0;
    S l = S(d.x, d.y); S t = l; l.a = k; r = t.a * d.z + t.b;
    o = vec4(r);
}
