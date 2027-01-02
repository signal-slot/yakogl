precision highp float;
precision highp int;
uniform highp vec4 d;
uniform float k;
uniform float q;
int n;
int g(inout int j) { j = 1; return int(d.z); }
void main() {
    float r = 0.0;
    int e[2]; e[0] = int(d.x); e[1] = int(d.y);
    n = int(q);
    int l = n; int t = l; e[t] = g(l);
    gl_FragColor = vec4(float(e[0]) + float(e[1]) * 2.0, r, float(n), 1.0);
}
