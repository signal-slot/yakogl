precision mediump float;
uniform highp vec4 d;
uniform float k;
uniform float q;
float G[2];
float k2;
int n;
float h() { G[0] = k; return d.z; }
float use(float p[2], float y) { return p[0] * y + p[1]; }
void main() {
    float r = 0.0;
    G[0] = d.x; G[1] = d.y; float t[2]; t[0] = G[0]; t[1] = G[1]; r = use(t, h());
    gl_FragColor = vec4(r);
}
