precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
uniform sampler2D s0;
vec4 whole() {
return texture2D(s0, refract(v.xy, h.xy, h.w)) * vec4(1.0, 0.5, 0.25, 1.0);
}
void main() {
gl_FragColor = whole();
}
