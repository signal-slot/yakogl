precision highp float;
varying highp vec4 v;
uniform vec4 u[3];
uniform vec4 h;
uniform vec4 w;
uniform int n;
uniform sampler2D s;
void main() {
    gl_FragColor = v;
    if (u[n].x > texture2D(s, vec2(h.x, w.y)).x) gl_FragColor = v.yxzw;
}
