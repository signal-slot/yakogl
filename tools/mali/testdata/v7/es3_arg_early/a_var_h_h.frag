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
    G[0] = d.x; G[1] = d.y; float[2] t = G; G[0] = k; r = t[0] * d.z + t[1];
    o = vec4(r);
}
