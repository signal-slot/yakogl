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
    for (int i = 0; i < 9; i++) {
        if (v.x > u1[n]) break;
        gl_FragColor += v.yxzw;
    }
}
