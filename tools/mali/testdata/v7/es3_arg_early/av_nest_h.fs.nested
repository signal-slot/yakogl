#version 300 es
precision highp float;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
vec4[2] G;
float k2;
int n;
float h() { G[0].x = k; return d.z; }
float h2() { return h() + 1.0; }
float use(vec4[2] p, float y) { return p[0].x * y + p[1].y; }
void main() {
    float r = 0.0;
    G[0] = vec4(d.x); G[1] = vec4(d.y); r = use(G, h2());
    o = vec4(r);
}
