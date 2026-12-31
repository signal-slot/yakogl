precision highp float;
varying highp vec4 v;
uniform vec4 u[3];
uniform vec4 h;
uniform vec4 w;
uniform int n;
void main() {
    gl_FragColor = v;
    if (abs(u[n].x) > dot(vec2(h.x, w.y), v.xy)) gl_FragColor = v.yxzw;
}
