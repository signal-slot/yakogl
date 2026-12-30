precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
void main() {
vec2 t = u.xy * u.zw;
vec2 s = u.wz + u.yy;
gl_FragColor = vec4(refract(t, s, h.w), dot(s, s), 1.0);
}
