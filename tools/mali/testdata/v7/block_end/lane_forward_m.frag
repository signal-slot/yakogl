precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
void main() {
gl_FragColor = vec4(v.w, 1.0, faceforward(h.xy, v.zw, v.xy));
}
