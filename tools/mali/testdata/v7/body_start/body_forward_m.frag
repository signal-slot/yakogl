precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
uniform sampler2D s0;
vec4 whole() {
return vec4(v.x * h.y, faceforward(h.xy, v.zw, v.xy), 0.5);
}
void main() {
gl_FragColor = whole();
}
