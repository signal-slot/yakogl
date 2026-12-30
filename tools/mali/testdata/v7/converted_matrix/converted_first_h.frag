precision highp float;
varying highp vec4 v;
uniform vec4 u;
uniform highp vec4 h;
uniform mediump mat2 m2;
uniform mediump vec3 y[3];
void main() {
vec2 t0 = h.zw - max(m2 * (u.zw + v.xw), 0.1);
gl_FragColor = vec4(v.y, h.z, refract(normalize(u.yy), normalize(t0), h.w));
}
