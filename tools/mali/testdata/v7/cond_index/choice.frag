precision highp float;
varying highp vec4 v;
uniform vec4 u[3];
uniform vec4 h;
uniform vec4 w;
uniform int n;
uniform bool q;
void main() {
    gl_FragColor = v;
    if (u[n].x + u[n + 1].y > (q ? h.x : v.y)) gl_FragColor = v.yxzw;
}
