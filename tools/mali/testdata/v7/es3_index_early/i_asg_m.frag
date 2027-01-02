#version 300 es
precision mediump float;
precision mediump int;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
int n;
void main() {
    float r = 0.0;
    int e[2]; e[0] = int(d.x); e[1] = int(d.y);
    n = int(q);
    int t = n; e[t] = int(float(n = 1));
    o = vec4(float(e[0]) + float(e[1]) * 2.0, r, float(n), 1.0);
}
