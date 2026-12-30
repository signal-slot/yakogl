precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
uniform sampler2D s0;
vec4 whole() {
vec2 t = m2 * v.xy;
return vec4(faceforward(t, u.xx, v.zx), 1.0, 0.0);
}
void main() {
gl_FragColor = whole();
}
