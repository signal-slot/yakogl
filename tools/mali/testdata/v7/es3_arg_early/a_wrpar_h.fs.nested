#version 300 es
precision highp float;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
float[2] G;
float k2;
int n;
float h() { G[0] = k; return d.z; }
float usw(float[2] p, float y) { p[0] += d.w; return p[0] * y + p[1]; }
void main() {
    float r = 0.0;
    G[0] = d.x; G[1] = d.y; r = usw(G, h());
    o = vec4(r);
}
