#version 300 es
precision mediump float;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
float G;
float k2;
int n;
float h() { G = k; return d.z; }
float use(float p, float y) { return p * y + p; }
void main() {
    float r = 0.0;
    G = d.x; float t = G; r = use(t, h());
    o = vec4(r);
}
