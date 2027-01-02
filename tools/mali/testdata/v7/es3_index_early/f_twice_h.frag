#version 300 es
precision highp float;
precision highp int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
int n;
float f() { n = 1; return d.z; }
void main() {
    float r = 0.0;
    float e[2]; e[0] = d.x; e[1] = k;
    n = int(q);
    int t = n; e[t] = f(); n = 0; int t2 = n; e[t2] = f();
    o = vec4(e[0] + e[1] * 2.0, r, float(n), 1.0);
}
