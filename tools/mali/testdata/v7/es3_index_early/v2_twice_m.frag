#version 300 es
precision mediump float;
precision mediump int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
int n;
vec2 f() { n = 1; return vec2(d.z, 1.0); }
void main() {
    float r = 0.0;
    vec2 e[2]; e[0] = d.xy; e[1] = d.zw;
    n = int(q);
    int t = n; e[t] = f(); n = 0; int t2 = n; e[t2] = f();
    o = vec4(e[0].x + e[0].y * 2.0 + e[1].x * 3.0 + e[1].y * 4.0, r, float(n), 1.0);
}
