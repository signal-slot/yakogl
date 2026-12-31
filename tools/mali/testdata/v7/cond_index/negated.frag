precision mediump float;
varying highp vec4 v;
uniform vec4 u[3];
uniform vec4 h;
uniform int n;
float g(vec2 p) {
    return p.x * 2.0 + p.y;
}
void main() {
    gl_FragColor = v;
    if (-u[n].x > abs(g(v.zw)) + h.y) gl_FragColor = v.yxzw;
}
