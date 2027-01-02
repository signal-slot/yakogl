precision highp float;
precision highp int;
uniform highp vec4 d;
uniform float k;
uniform float q;
int n;
void main() {
    float r = 0.0;
    float e[2]; e[0] = d.x; e[1] = k;
    n = int(q);
    int t = n; e[t] = float(n = 1);
    gl_FragColor = vec4(e[0] + e[1] * 2.0, r, float(n), 1.0);
}
