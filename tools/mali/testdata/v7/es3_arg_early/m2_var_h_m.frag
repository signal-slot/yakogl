#version 300 es
precision mediump float;
out highp vec4 o;
uniform highp vec4 d;
uniform float k;
uniform float q;
mat2 G;
float k2;
int n;
float h() { G[0].x = k; return d.z; }
float use(mat2 p, float y) { return p[0].x * y + p[1].y; }
void main() {
    float r = 0.0;
    G = mat2(d.x, 0.0, 0.0, d.y); mat2 t = G; r = use(t, h());
    o = vec4(r);
}
