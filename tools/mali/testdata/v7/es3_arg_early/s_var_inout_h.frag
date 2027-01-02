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
float wi(inout S x) { x.a = k; return d.z; }
float use(S p, float y) { return p.a * y + p.b; }
void main() {
    float r = 0.0;
    S l = S(d.x, d.y); r = use(l, wi(l));
    o = vec4(r);
}
