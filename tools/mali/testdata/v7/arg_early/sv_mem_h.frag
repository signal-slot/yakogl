precision highp float;
uniform highp vec4 d;
uniform float k;
uniform float q;
struct V { vec3 p; float q; };
V G;
float k2;
int n;
void main() {
    float r = 0.0;
    G = V(vec3(d.x, 1.0, 1.0), d.y); V t = G; r = (t.p.x * d.z + t.q) * d.w;
    gl_FragColor = vec4(r);
}
