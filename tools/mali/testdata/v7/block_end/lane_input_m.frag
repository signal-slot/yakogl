precision mediump float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
void main() {
vec2 t = h.zw - max(m2 * (u.zw + v.xw), 0.1);
gl_FragColor = vec4(v.y, h.z * 0.5, refract(normalize(u.yy), normalize(t), h.w));
}
