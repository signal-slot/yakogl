precision highp float;
varying highp vec4 v;
varying highp vec4 w;
uniform vec4 u;
uniform highp vec4 h;
uniform int n;
uniform bool q;
uniform mat2 m2;
uniform mat3 m3;
void main() {
vec2 t0 = m2 * w.zy;
vec2 t1 = m2 * v.zz;
gl_FragColor = vec4(distance(t0, v.yz), 1.0, h.z, distance(t1, v.wy));
}
