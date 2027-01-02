precision highp float;
uniform highp vec4 d;
uniform int u;
mediump vec4 e[2];
int n;
float h() { e[0] = d.zwzw; e[1] = d.wzwz; n = 1; return d.z; }
float use(mediump vec4 a, mediump vec4 b, float c) { return a.x * b.y + c; }
void main() {
    e[0] = d; e[1] = d.yxwz; n = u; float r = use(e[n], e[1 - n], h());
    gl_FragColor = vec4(r, e[0].x, e[1].y, 1.0);
}
