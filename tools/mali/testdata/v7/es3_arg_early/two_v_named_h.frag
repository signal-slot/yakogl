#version 300 es
precision highp float;
precision highp int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
vec3 A; vec3 B;
float h() { A = vec3(k); B = vec3(k + 1.0); return d.z; }
float use(vec3 a, vec3 b, float c) { return dot(a, b) * c; }
void main() {
    float r = 0.0;
    A = d.xyz; B = d.yzw; vec3 t = A; vec3 t2 = B; r = use(t, t2, h());
    o = vec4(r);
}
