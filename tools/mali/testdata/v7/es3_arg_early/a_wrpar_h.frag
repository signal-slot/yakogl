#version 300 es
precision highp float;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
float[2] G;
float k2;
int n;
void main() {
    float r = 0.0;
    G[0] = d.x; G[1] = d.y; vec2 t = vec2(G[0], G[1]); r = (t.x + d.w) * d.z + t.y;
    o = vec4(r);
}
