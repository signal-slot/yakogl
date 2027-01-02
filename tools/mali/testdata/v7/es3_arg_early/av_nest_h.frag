#version 300 es
precision highp float;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
vec4[2] G;
float k2;
int n;
void main() {
    float r = 0.0;
    G[0] = vec4(d.x); G[1] = vec4(d.y); vec2 t = vec2(G[0].x, G[1].y); r = t.x * (d.z + 1.0) + t.y;
    o = vec4(r);
}
