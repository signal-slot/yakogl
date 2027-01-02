precision highp float;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct S { float a; float b; };
S G;
float k2;
int n;
void main() {
    float r = 0.0;
    G = S(d.x, d.y); S t = G; G.a = k; r = t.a * k + t.b + G.a;
    gl_FragColor = vec4(r);
}
