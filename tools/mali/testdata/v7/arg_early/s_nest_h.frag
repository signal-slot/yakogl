precision highp float;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { float a; float b; };
S G;
float k2;
int n;
float h() { G.a = k; return d.z; }
float h2() { return h() + 1.0; }
float use(S p, float y) { return p.a * y + p.b; }
void main() {
    float r = 0.0;
    G = S(d.x, d.y); r = use(G, h2());
    gl_FragColor = vec4(r);
}
