precision highp float;
uniform highp vec4 d;
uniform float k;
uniform float q;
vec4 G;
float k2;
int n;
float i2() { n = 1; return d.z; }
float use(vec4 p, float y) { return p.x * y + p.y; }
void main() {
    float r = 0.0;
    vec4 e[2]; G = vec4(d.x, d.y, 0.0, 1.0); e[0] = G; G.x = k; e[1] = G; n = 0; r = use(e[n], i2());
    gl_FragColor = vec4(r);
}
