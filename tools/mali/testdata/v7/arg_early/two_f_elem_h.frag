precision highp float;
precision highp int;
uniform highp vec4 d;
uniform float k;
uniform float q;
float E[2]; int n;
float h() { E[0] = k; E[1] = k + 1.0; return d.z; }
float use(float a, float b, float c) { return a * c + b; }
void main() {
    float r = 0.0;
    E[0] = d.x; E[1] = d.y; n = int(q); float t = E[n]; float t2 = E[1 - n]; r = use(t, t2, h());
    gl_FragColor = vec4(r);
}
