precision mediump float;
varying highp vec4 v;
varying mediump vec4 w;
uniform vec4 u;
uniform highp vec4 h;
uniform mat2 m2;
uniform mat3 m3;
void main() {
vec3 t = u.xzy * m3 * v.yzx * 0.3;
gl_FragColor = vec4(faceforward(t, v.zwy, h.yyw), 1.0);
}
