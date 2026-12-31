precision mediump float;
varying highp vec4 v;
uniform float u1[4];
uniform vec4 ua[4];
uniform highp float h;
uniform int n;
uniform int ia[4];
uniform float f;
void main() {
    gl_FragColor = v;
    if (v.x > u1[int(v.y)]) gl_FragColor = v.yxzw;
}
