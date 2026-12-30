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
vec2 t0 = 0.3 * abs(m2 * w.zy);
vec2 t1 = m2 * u.zz;
gl_FragColor = vec4(distance(t0, u.yz), u.x, h.z * 0.5, distance(h.ww * t1, v.wy));
}
