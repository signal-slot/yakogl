precision highp float;
uniform highp vec4 d;
uniform float k;
uniform float q;
mat4 G;
float k2;
int n;
float h() { G[0].x = k; return d.z; }
float use(mat4 p, float y) { return p[0].x * y + p[3].y; }
void main() {
    float r = 0.0;
    G = mat4(d.x, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, d.y, 0.0, 1.0); r = use(G, h());
    gl_FragColor = vec4(r);
}
