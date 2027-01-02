#version 300 es
precision mediump float;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
float[2] G;
float k2;
int n;
float h() { G[0] = k; return d.z; }
float use(float[2] p, float y) { return p[0] * y + p[1]; }
void main() {
    float r = 0.0;
    G[0] = d.x; G[1] = d.y; float t[2] = G; r = use(t, h());
    o = vec4(r);
}
