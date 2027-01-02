#version 300 es
precision highp float;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
mat2 G;
float k2;
int n;
void main() {
    float r = 0.0;
    G = mat2(d.x, 0.0, 0.0, d.y); mat2 t = G; G[0].x = k; r = t[0].x * d.z + t[1].y;
    o = vec4(r);
}
