#version 300 es
precision highp float;
precision highp int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
int n;
vec4 f() { n = 1; return vec4(d.z); }
vec4 f2() { return f(); }
void main() {
    float r = 0.0;
    vec4 e[2]; e[0] = d; e[1] = d.wzyx;
    n = int(q);
    int t = n; e[t] = f2();
    o = vec4(dot(e[0], vec4(1.0, 2.0, 3.0, 4.0)) + dot(e[1], vec4(5.0, 6.0, 7.0, 8.0)), r, float(n), 1.0);
}
