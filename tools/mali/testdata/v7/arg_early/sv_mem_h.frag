precision highp float;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct V { vec3 p; float q; };
V G;
float k2;
int n;
struct W { float z; V t; };
W w;
float hw() { w.t.p.x = k; return d.z; }
float use(V p, float y) { return p.p.x * y + p.q; }
void main() {
    float r = 0.0;
    G = V(vec3(d.x, 1.0, 1.0), d.y); w.z = d.w; w.t = G; r = use(w.t, hw()) * w.z;
    gl_FragColor = vec4(r);
}
