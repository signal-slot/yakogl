precision mediump float;
varying highp vec4 v;
varying mediump vec4 w;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
uniform mat3 m3;
void main() {
vec3 t = u.xzy * m3 * 0.3;
vec3 f = faceforward(t, v.zwy, h.yyw);
gl_FragColor = vec4(f, 1.0);
}
